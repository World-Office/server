//! `xl/*` - workbook, worksheets, styles, defined names and rich values
//! (SpreadsheetML).

use std::io::Cursor;

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Result};

use crate::model::*;
use crate::parser::OoxmlParser;

impl OoxmlParser {
    // --- XLSX Parsing ---

    /// Parse XLSX workbook from xl/workbook.xml and related files.
    pub fn parse_xlsx(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<XlsxWorkbook> {
        // Parse workbook.xml to get sheet names and relationships
        let workbook_xml = self.read_zip_entry(archive, "xl/workbook.xml")?;
        let workbook_doc = XmlDoc::parse(&workbook_xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid workbook.xml: {}", e),
        })?;

        // Parse workbook relationships to map sheet IDs to file paths
        let workbook_rels_xml = self.read_zip_entry(archive, "xl/_rels/workbook.xml.rels")?;
        let workbook_rels_doc =
            XmlDoc::parse(&workbook_rels_xml).map_err(|e| CoreError::Parse {
                format: "ooxml".into(),
                message: format!("Invalid workbook.xml.rels: {}", e),
            })?;

        // Extract shared strings
        let shared_strings = self.extract_shared_strings(archive)?;

        // Parse styles
        let styles = self.parse_xlsx_styles(archive)?;

        // Parse defined names
        let defined_names = self.parse_xlsx_defined_names(archive)?;

        // Parse workbook properties
        let properties = self.parse_xlsx_workbook_properties(&workbook_doc)?;

        // Parse sheets
        let sheets = self.parse_xlsx_sheets(
            archive,
            &workbook_doc,
            &workbook_rels_doc,
            &shared_strings,
            &styles,
        )?;

        Ok(XlsxWorkbook {
            properties,
            sheets,
            shared_strings,
            styles,
            defined_names,
        })
    }

    /// Reuse the spreadsheetml page-margins reader for chart print settings.
    pub(crate) fn parse_xlsx_page_margins(elem: roxmltree::Node) -> XlsxPageMargins {
        let mut margins = XlsxPageMargins::default();
        for (attr, field) in [
            ("left", &mut margins.left),
            ("right", &mut margins.right),
            ("top", &mut margins.top),
            ("bottom", &mut margins.bottom),
            ("header", &mut margins.header),
            ("footer", &mut margins.footer),
        ] {
            if let Some(v) = elem.attribute(attr).and_then(|v| v.parse().ok()) {
                *field = v;
            }
        }
        margins
    }

    /// Reuse the spreadsheetml header/footer reader for chart print settings.
    pub(crate) fn parse_xlsx_header_footer(elem: roxmltree::Node) -> XlsxHeaderFooter {
        let mut hf = XlsxHeaderFooter {
            different_odd_even: elem.attribute("differentOddEven") == Some("1"),
            different_first: elem.attribute("differentFirst") == Some("1"),
            ..Default::default()
        };
        for part in elem.children() {
            if !part.is_element() {
                continue;
            }
            let text = part.text().map(|t| t.to_string());
            match part.tag_name().name() {
                "oddHeader" => hf.odd_header = text,
                "oddFooter" => hf.odd_footer = text,
                "evenHeader" => hf.even_header = text,
                "evenFooter" => hf.even_footer = text,
                "firstHeader" => hf.first_header = text,
                "firstFooter" => hf.first_footer = text,
                _ => {}
            }
        }
        hf
    }

    pub(crate) fn parse_xlsx_workbook_properties(
        &self,
        doc: &XmlDoc,
    ) -> Result<XlsxWorkbookProperties> {
        let workbook_elem = doc
            .descendants()
            .find(|n| n.has_tag_name("workbook") && n.tag_name().namespace() == Some(Self::S_NS));

        let mut properties = XlsxWorkbookProperties::default();

        if let Some(workbook_elem) = workbook_elem {
            // Parse date1904 attribute
            if let Some(date_1904) = workbook_elem.attribute("date1904") {
                properties.date_1904 = date_1904 == "1";
            }

            // Parse workbookView
            for view_elem in workbook_elem.descendants() {
                if view_elem.has_tag_name("workbookView")
                    && view_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(active_tab) = view_elem.attribute("activeTab") {
                        properties.active_tab = active_tab.parse().ok();
                    }
                    if let Some(first_sheet) = view_elem.attribute("firstSheet") {
                        properties.first_sheet = first_sheet.parse().ok();
                    }
                    properties.view = view_elem.attribute("view").map(|s| s.to_string());
                    break;
                }
            }

            // ORM-06: `fileSharing` (read-only-recommended + author stamp).
            properties.file_sharing = workbook_elem
                .children()
                .find(|n| {
                    n.has_tag_name("fileSharing") && n.tag_name().namespace() == Some(Self::S_NS)
                })
                .map(|fs| XlsxFileSharing {
                    read_only_recommended: Self::parse_xlsx_flag(fs, "readOnlyRecommended"),
                    user_name: fs.attribute("userName").map(|v| v.to_string()),
                    create_date_time_stamp: fs
                        .attribute("createDateTimeStamp")
                        .map(|v| v.to_string()),
                });

            // ORM-06: `workbookProtection` (lock flags + password hash).
            properties.workbook_protection = workbook_elem
                .children()
                .find(|n| {
                    n.has_tag_name("workbookProtection")
                        && n.tag_name().namespace() == Some(Self::S_NS)
                })
                .map(|prot| XlsxWorkbookProtection {
                    lock_structure: Self::parse_xlsx_flag(prot, "lockStructure"),
                    lock_windows: Self::parse_xlsx_flag(prot, "lockWindows"),
                    lock_revision: Self::parse_xlsx_flag(prot, "lockRevision"),
                    workbook_password: prot.attribute("workbookPassword").map(|v| v.to_string()),
                    workbook_password_crc: prot
                        .attribute("workbookPasswordCRC")
                        .and_then(|v| v.parse().ok()),
                    algorithm_name: prot.attribute("algorithmName").map(|v| v.to_string()),
                    hash_value: prot.attribute("hashValue").map(|v| v.to_string()),
                    salt_value: prot.attribute("saltValue").map(|v| v.to_string()),
                    spin_count: prot.attribute("spinCount").and_then(|v| v.parse().ok()),
                });
        }

        Ok(properties)
    }

    /// An OOXML boolean flag attribute: `"1"`/`"true"` mean on, an absent
    /// attribute stays `None` (so serializer defaults are preserved).
    pub(crate) fn parse_xlsx_flag(elem: roxmltree::Node, name: &str) -> Option<bool> {
        elem.attribute(name).map(|v| v == "1" || v == "true")
    }

    // --- ORM-06: XLSX rich values (xl/richData/richValue.xml) ---

    /// Parse the `xl/richData/richValue.xml` part (Excel 365 rich values:
    /// images and formatted objects embedded in cells). Missing part ->
    /// an empty vector, so ordinary books are unaffected.
    pub fn parse_xlsx_rich_values(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<XlsxRichValue>> {
        if archive.by_name("xl/richData/richValue.xml").is_err() {
            return Ok(Vec::new());
        }
        let xml = self.read_zip_entry(archive, "xl/richData/richValue.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid richValue.xml: {}", e),
        })?;

        let mut rich_values = Vec::new();
        for rv_elem in doc.descendants().filter(|n| n.has_tag_name("rv")) {
            let mut value = XlsxRichValue::default();
            for child in rv_elem.children().filter(|n| n.is_element()) {
                match child.tag_name().name() {
                    "rvb" => {
                        value.blob = child.text().and_then(|t| t.trim().parse().ok());
                    }
                    "rvc" | "rvd" | "rvs" => {
                        value.records.push(XlsxRichValueRecord {
                            t: child.attribute("t").and_then(|v| v.parse().ok()),
                            v: child.attribute("v").map(|v| v.to_string()),
                        });
                    }
                    _ => {}
                }
            }
            rich_values.push(value);
        }
        Ok(rich_values)
    }

    pub(crate) fn parse_xlsx_sheets(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        workbook_doc: &XmlDoc,
        workbook_rels_doc: &XmlDoc,
        shared_strings: &[String],
        styles: &XlsxStyles,
    ) -> Result<Vec<XlsxSheet>> {
        let mut sheets = Vec::new();

        // Build sheet ID to relationship mapping
        let mut sheet_id_to_rels: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for rel_elem in workbook_rels_doc.descendants() {
            if rel_elem.has_tag_name("Relationship")
                && rel_elem.tag_name().namespace() == Some(Self::S_R_NS)
            {
                if let (Some(id), Some(target)) =
                    (rel_elem.attribute("Id"), rel_elem.attribute("Target"))
                {
                    if target.starts_with("worksheets/sheet") {
                        sheet_id_to_rels.insert(id.to_string(), target.to_string());
                    }
                }
            }
        }

        // Parse sheets from workbook.xml
        for sheet_elem in workbook_doc.descendants() {
            if sheet_elem.has_tag_name("sheet")
                && sheet_elem.tag_name().namespace() == Some(Self::S_NS)
            {
                let name = sheet_elem.attribute("name").unwrap_or("Sheet1").to_string();
                let sheet_id_attr = sheet_elem.attribute("sheetId").unwrap_or("1");
                let sheet_id: u32 = sheet_id_attr.parse().unwrap_or(1);
                let r_id = sheet_elem.attribute("id").unwrap_or("rId1").to_string();

                // Get sheet state
                let state = if let Some(state_attr) = sheet_elem.attribute("state") {
                    match state_attr {
                        "hidden" => SheetState::Hidden,
                        "veryHidden" => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    }
                } else {
                    SheetState::Visible
                };

                // Find the worksheet file path
                let worksheet_path = if let Some(target) = sheet_id_to_rels.get(&r_id) {
                    format!("xl/{}", target)
                } else {
                    format!("xl/worksheets/sheet{}.xml", sheet_id)
                };

                // Parse the worksheet
                let worksheet_xml = self
                    .read_zip_entry(archive, &worksheet_path)
                    .unwrap_or_default();
                let worksheet_doc =
                    XmlDoc::parse(&worksheet_xml).map_err(|e| CoreError::Parse {
                        format: "ooxml".into(),
                        message: format!("Invalid worksheet {}: {}", worksheet_path, e),
                    })?;

                let (rows, cols, merges, mut sheet_properties) =
                    self.parse_xlsx_worksheet(&worksheet_doc, shared_strings, styles)?;

                // ORM-06: external hyperlink targets live in the
                // worksheet-level rels part (xl/worksheets/_rels/sheetN.xml.rels).
                // Resolve r:id -> target so the model carries usable URLs.
                let mut link_targets: std::collections::HashMap<String, String> =
                    std::collections::HashMap::new();
                let rels_path = worksheet_rels_path(&worksheet_path);
                if let Ok(rels_xml) = self.read_zip_entry(archive, &rels_path) {
                    if let Ok(rels_doc) = XmlDoc::parse(&rels_xml) {
                        for rel_elem in rels_doc.descendants() {
                            if rel_elem.has_tag_name("Relationship") {
                                if let (Some(id), Some(target)) =
                                    (rel_elem.attribute("Id"), rel_elem.attribute("Target"))
                                {
                                    link_targets.insert(id.to_string(), target.to_string());
                                }
                            }
                        }
                    }
                }
                for hl in &mut sheet_properties.hyperlinks {
                    if let Some(rid) = hl.r_id.as_deref() {
                        if let Some(target) = link_targets.get(rid) {
                            hl.target = Some(target.clone());
                        }
                    }
                }

                sheets.push(XlsxSheet {
                    name,
                    sheet_id,
                    state,
                    rows,
                    cols,
                    merges,
                    properties: sheet_properties,
                });
            }
        }

        Ok(sheets)
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn parse_xlsx_worksheet(
        &self,
        doc: &XmlDoc,
        shared_strings: &[String],
        _styles: &XlsxStyles,
    ) -> Result<(
        Vec<XlsxRow>,
        Vec<XlsxCol>,
        Vec<XlsxMergeCell>,
        XlsxSheetProperties,
    )> {
        let mut rows = Vec::new();
        let mut cols = Vec::new();
        let mut merges = Vec::new();
        let mut sheet_properties = XlsxSheetProperties::default();

        // Parse sheet properties
        let worksheet_elem = doc
            .descendants()
            .find(|n| n.has_tag_name("worksheet") && n.tag_name().namespace() == Some(Self::S_NS));

        if let Some(worksheet_elem) = worksheet_elem {
            // Parse sheet properties
            for prop_elem in worksheet_elem.descendants() {
                if prop_elem.has_tag_name("sheetPr")
                    && prop_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(tab_color) = prop_elem.attribute("tabColor") {
                        sheet_properties.tab_color = Some(tab_color.to_string());
                    }
                } else if prop_elem.has_tag_name("sheetView")
                    && prop_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(zoom_scale) = prop_elem.attribute("zoomScale") {
                        sheet_properties.zoom_scale = zoom_scale.parse().ok();
                    }
                    if let Some(zoom_scale_normal) = prop_elem.attribute("zoomScaleNormal") {
                        sheet_properties.zoom_scale_normal = zoom_scale_normal.parse().ok();
                    }
                    if let Some(zoom_scale_page_layout_view) =
                        prop_elem.attribute("zoomScalePageLayoutView")
                    {
                        sheet_properties.zoom_scale_page_layout_view =
                            zoom_scale_page_layout_view.parse().ok();
                    }
                    if let Some(workbook_view_id) = prop_elem.attribute("workbookViewId") {
                        sheet_properties.workbook_view_id = workbook_view_id.parse().ok();
                    }
                }
            }

            // ORM-06: print model (pageMargins / pageSetup / headerFooter /
            // rowBreaks / colBreaks) so print + PDF export parity is kept.
            for elem in worksheet_elem.descendants() {
                if elem.has_tag_name("pageMargins")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut margins = XlsxPageMargins::default();
                    if let Some(v) = elem.attribute("left").and_then(|v| v.parse().ok()) {
                        margins.left = v;
                    }
                    if let Some(v) = elem.attribute("right").and_then(|v| v.parse().ok()) {
                        margins.right = v;
                    }
                    if let Some(v) = elem.attribute("top").and_then(|v| v.parse().ok()) {
                        margins.top = v;
                    }
                    if let Some(v) = elem.attribute("bottom").and_then(|v| v.parse().ok()) {
                        margins.bottom = v;
                    }
                    if let Some(v) = elem.attribute("header").and_then(|v| v.parse().ok()) {
                        margins.header = v;
                    }
                    if let Some(v) = elem.attribute("footer").and_then(|v| v.parse().ok()) {
                        margins.footer = v;
                    }
                    sheet_properties.print.page_margins = Some(margins);
                } else if elem.has_tag_name("pageSetup")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut setup = XlsxPageSetup {
                        paper_size: elem.attribute("paperSize").and_then(|v| v.parse().ok()),
                        orientation: elem.attribute("orientation").map(|v| v.to_string()),
                        scale: elem.attribute("scale").and_then(|v| v.parse().ok()),
                        page_order: elem.attribute("pageOrder").map(|v| v.to_string()),
                        fit_to_width: elem.attribute("fitToWidth").and_then(|v| v.parse().ok()),
                        fit_to_height: elem.attribute("fitToHeight").and_then(|v| v.parse().ok()),
                        first_page_number: elem
                            .attribute("firstPageNumber")
                            .and_then(|v| v.parse().ok()),
                        use_first_page_number: elem.attribute("useFirstPageNumber") == Some("1"),
                        black_and_white: elem.attribute("blackAndWhite") == Some("1"),
                        draft: elem.attribute("draft") == Some("1"),
                        horizontal_dpi: elem
                            .attribute("horizontalDpi")
                            .and_then(|v| v.parse().ok()),
                        vertical_dpi: elem.attribute("verticalDpi").and_then(|v| v.parse().ok()),
                        copies: elem.attribute("copies").and_then(|v| v.parse().ok()),
                        r_id: None,
                    };
                    if let Some(rid) = elem.attribute((Self::S_R_NS, "id")) {
                        setup.r_id = Some(rid.to_string());
                    }
                    sheet_properties.print.page_setup = Some(setup);
                } else if elem.has_tag_name("headerFooter")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut hf = XlsxHeaderFooter {
                        different_odd_even: elem.attribute("differentOddEven") == Some("1"),
                        different_first: elem.attribute("differentFirst") == Some("1"),
                        ..Default::default()
                    };
                    for part in elem.children() {
                        if !part.is_element() {
                            continue;
                        }
                        let text = part.text().map(|t| t.to_string());
                        match part.tag_name().name() {
                            "oddHeader" => hf.odd_header = text,
                            "oddFooter" => hf.odd_footer = text,
                            "evenHeader" => hf.even_header = text,
                            "evenFooter" => hf.even_footer = text,
                            "firstHeader" => hf.first_header = text,
                            "firstFooter" => hf.first_footer = text,
                            _ => {}
                        }
                    }
                    sheet_properties.print.header_footer = Some(hf);
                } else if elem.has_tag_name("rowBreaks")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    for brk_elem in elem.descendants().filter(|n| {
                        n.has_tag_name("brk") && n.tag_name().namespace() == Some(Self::S_NS)
                    }) {
                        sheet_properties
                            .print
                            .row_breaks
                            .push(Self::parse_xlsx_brk(brk_elem));
                    }
                } else if elem.has_tag_name("colBreaks")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    for brk_elem in elem.descendants().filter(|n| {
                        n.has_tag_name("brk") && n.tag_name().namespace() == Some(Self::S_NS)
                    }) {
                        sheet_properties
                            .print
                            .col_breaks
                            .push(Self::parse_xlsx_brk(brk_elem));
                    }
                }
            }

            // ORM-06: cell hyperlinks (the single most common interactive
            // feature — previously dropped on import).
            for link_elem in worksheet_elem.descendants() {
                if link_elem.has_tag_name("hyperlink")
                    && link_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let rid = link_elem
                        .attribute((Self::S_R_NS, "id"))
                        .map(|v| v.to_string());
                    sheet_properties.hyperlinks.push(XlsxHyperlink {
                        ref_range: link_elem.attribute("ref").unwrap_or_default().to_string(),
                        r_id: rid,
                        target: None,
                        location: link_elem.attribute("location").map(|v| v.to_string()),
                        display: link_elem.attribute("display").map(|v| v.to_string()),
                        tooltip: link_elem.attribute("tooltip").map(|v| v.to_string()),
                    });
                }
            }

            // ORM-06: conditional formatting — the visual rule kinds
            // (colorScale / dataBar / iconSet) plus the attribute-only
            // kinds (cellIs / expression / top10 / ...) so dashboards keep
            // their exact visuals across a round trip.
            for cf_elem in worksheet_elem.descendants() {
                if cf_elem.has_tag_name("conditionalFormatting")
                    && cf_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut block = XlsxConditionalFormatting {
                        sqref: cf_elem.attribute("sqref").unwrap_or_default().to_string(),
                        rules: Vec::new(),
                    };
                    for rule_elem in cf_elem.children().filter(|n| n.is_element()) {
                        if !rule_elem.has_tag_name("cfRule") {
                            continue;
                        }
                        block.rules.push(Self::parse_xlsx_cf_rule(rule_elem));
                    }
                    sheet_properties.conditional_formatting.push(block);
                }
            }

            // Parse columns
            for col_elem in worksheet_elem.descendants() {
                if col_elem.has_tag_name("col")
                    && col_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let min: u32 = col_elem
                        .attribute("min")
                        .unwrap_or("1")
                        .parse()
                        .unwrap_or(1);
                    let max: u32 = col_elem
                        .attribute("max")
                        .unwrap_or("1")
                        .parse()
                        .unwrap_or(1);
                    let width: Option<f64> =
                        col_elem.attribute("width").and_then(|w| w.parse().ok());
                    let style: Option<u32> =
                        col_elem.attribute("style").and_then(|s| s.parse().ok());
                    let hidden = col_elem.attribute("hidden") == Some("1");
                    let best_fit = col_elem.attribute("bestFit") == Some("1");
                    let custom_width = col_elem.attribute("customWidth") == Some("1");

                    cols.push(XlsxCol {
                        min,
                        max,
                        width,
                        style,
                        hidden,
                        best_fit,
                        custom_width,
                    });
                }
            }

            // Parse merge cells
            for merge_cell_elem in worksheet_elem.descendants() {
                if merge_cell_elem.has_tag_name("mergeCell")
                    && merge_cell_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(ref_range) = merge_cell_elem.attribute("ref") {
                        merges.push(XlsxMergeCell {
                            ref_range: ref_range.to_string(),
                        });
                    }
                }
            }

            // Parse rows
            for row_elem in worksheet_elem.descendants() {
                if row_elem.has_tag_name("row")
                    && row_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let r: u32 = row_elem.attribute("r").unwrap_or("1").parse().unwrap_or(1);
                    let ht: Option<f64> = row_elem.attribute("ht").and_then(|h| h.parse().ok());
                    let hidden = row_elem.attribute("hidden") == Some("1");
                    let s: Option<u32> = row_elem.attribute("s").and_then(|s| s.parse().ok());
                    let spans = row_elem.attribute("spans").map(|s| s.to_string());

                    let mut cells = Vec::new();
                    for cell_elem in row_elem.descendants() {
                        if cell_elem.has_tag_name("c")
                            && cell_elem.tag_name().namespace() == Some(Self::S_NS)
                        {
                            let cell = self.parse_xlsx_cell(cell_elem, shared_strings)?;
                            cells.push(cell);
                        }
                    }

                    rows.push(XlsxRow {
                        r,
                        ht,
                        hidden,
                        s,
                        cells,
                        spans,
                    });
                }
            }

            // ORM-06: dynamic arrays (`f[@t="array"]`), rich-value cell
            // links (`c/@vm`) and the `<metadata>` blocks they point into.
            // Excel 365 spill formulas and in-cell rich values previously
            // collapsed to plain values on import.
            for cell_elem in worksheet_elem.descendants() {
                if !(cell_elem.has_tag_name("c")
                    && cell_elem.tag_name().namespace() == Some(Self::S_NS))
                {
                    continue;
                }
                let cell_ref = match cell_elem.attribute("r") {
                    Some(r) => r.to_string(),
                    None => continue,
                };
                if let Some(f_elem) = cell_elem
                    .children()
                    .find(|n| n.has_tag_name("f") && n.tag_name().namespace() == Some(Self::S_NS))
                {
                    if f_elem.attribute("t") == Some("array") {
                        sheet_properties.dynamic_arrays.push(XlsxDynamicArray {
                            cell_ref: cell_ref.clone(),
                            ref_range: f_elem.attribute("ref").map(|v| v.to_string()),
                            aca: f_elem.attribute("aca") == Some("1"),
                            cm: cell_elem
                                .attribute("cm")
                                .or_else(|| f_elem.attribute("cm"))
                                .and_then(|v| v.parse().ok()),
                            formula: f_elem.text().unwrap_or_default().to_string(),
                        });
                    }
                }
                if let Some(vm) = cell_elem.attribute("vm").and_then(|v| v.parse().ok()) {
                    sheet_properties
                        .rich_value_refs
                        .push(XlsxRichValueRef { cell_ref, vm });
                }
            }

            // ORM-06: the worksheet `<metadata>` block behind `c/@cm` and
            // `c/@vm` (dynamic-array + rich-value metadata records).
            if let Some(meta_elem) = worksheet_elem.children().find(|n| {
                n.has_tag_name("metadata") && n.tag_name().namespace() == Some(Self::S_NS)
            }) {
                let mut metadata = XlsxMetadata::default();
                for child in meta_elem.children().filter(|n| n.is_element()) {
                    match child.tag_name().name() {
                        "metadataTypes" => {
                            for t in child
                                .children()
                                .filter(|n| n.is_element() && n.has_tag_name("metadataType"))
                            {
                                if let Some(name) = t.attribute("name") {
                                    metadata.metadata_types.push(name.to_string());
                                }
                            }
                        }
                        "cellMetadata" => {
                            metadata.cell_metadata = Self::parse_xlsx_metadata_blocks(child);
                        }
                        "valueMetadata" => {
                            metadata.value_metadata = Self::parse_xlsx_metadata_blocks(child);
                        }
                        _ => {}
                    }
                }
                sheet_properties.metadata = Some(metadata);
            }
        }

        Ok((rows, cols, merges, sheet_properties))
    }

    /// Parse a `<brk id=".." min=".." max=".." man=".."/>` page break.
    pub(crate) fn parse_xlsx_brk(elem: roxmltree::Node) -> XlsxBrk {
        XlsxBrk {
            id: elem
                .attribute("id")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            min: elem
                .attribute("min")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            max: elem
                .attribute("max")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            man: elem.attribute("man") == Some("1"),
        }
    }

    /// The `<bk>` blocks of a `<cellMetadata>` / `<valueMetadata>` element
    /// (ORM-06): each block is its `<rc t=".." v=".."/>` records, in order.
    pub(crate) fn parse_xlsx_metadata_blocks(
        elem: roxmltree::Node,
    ) -> Vec<Vec<XlsxMetadataRecord>> {
        elem.children()
            .filter(|n| n.is_element() && n.has_tag_name("bk"))
            .map(|bk| {
                bk.children()
                    .filter(|n| n.is_element() && n.has_tag_name("rc"))
                    .map(|rc| XlsxMetadataRecord {
                        t: rc.attribute("t").and_then(|v| v.parse().ok()),
                        v: rc.attribute("v").and_then(|v| v.parse().ok()),
                    })
                    .collect()
            })
            .collect()
    }

    /// One `<cfRule>`: attributes + optional type-specific element.
    pub(crate) fn parse_xlsx_cf_rule(elem: roxmltree::Node) -> XlsxConditionalFormatRule {
        let mut rule = XlsxConditionalFormatRule {
            rule_type: elem.attribute("type").unwrap_or_default().to_string(),
            priority: elem.attribute("priority").and_then(|v| v.parse().ok()),
            stop_if_true: elem.attribute("stopIfTrue") == Some("1"),
            dxf_id: elem.attribute("dxfId").and_then(|v| v.parse().ok()),
            operator: elem.attribute("operator").map(|v| v.to_string()),
            text: elem.attribute("text").map(|v| v.to_string()),
            time_period: elem.attribute("timePeriod").map(|v| v.to_string()),
            rank: elem.attribute("rank").and_then(|v| v.parse().ok()),
            percent: elem.attribute("percent").map(|v| v == "1"),
            bottom: elem.attribute("bottom").map(|v| v == "1"),
            above_average: elem.attribute("aboveAverage").map(|v| v == "1"),
            formulas: Vec::new(),
            kind: XlsxConditionalFormatKind::Plain,
        };
        for child in elem.children().filter(|n| n.is_element()) {
            match child.tag_name().name() {
                "formula" => rule
                    .formulas
                    .push(child.text().unwrap_or_default().to_string()),
                "colorScale" => {
                    rule.kind =
                        XlsxConditionalFormatKind::ColorScale(Self::parse_xlsx_color_scale(child));
                }
                "dataBar" => {
                    rule.kind =
                        XlsxConditionalFormatKind::DataBar(Self::parse_xlsx_data_bar(child));
                }
                "iconSet" => {
                    rule.kind =
                        XlsxConditionalFormatKind::IconSet(Self::parse_xlsx_icon_set(child));
                }
                _ => {}
            }
        }
        rule
    }

    /// A CF/dxf color reference: rgb hex, theme index (+tint) or legacy
    /// indexed palette entry.
    pub(crate) fn parse_xlsx_cf_color(elem: roxmltree::Node) -> Option<XlsxCfColor> {
        Some(XlsxCfColor {
            rgb: elem.attribute("rgb").map(|v| v.to_string()),
            theme: elem.attribute("theme").and_then(|v| v.parse().ok()),
            indexed: elem.attribute("indexed").and_then(|v| v.parse().ok()),
            tint: elem.attribute("tint").and_then(|v| v.parse().ok()),
        })
    }

    pub(crate) fn parse_xlsx_cfvo(elem: roxmltree::Node) -> XlsxCfvo {
        XlsxCfvo {
            cfvo_type: elem.attribute("type").unwrap_or("num").to_string(),
            val: elem.attribute("val").map(|v| v.to_string()),
            gte: elem.attribute("gte") != Some("0"),
        }
    }

    pub(crate) fn parse_xlsx_color_scale(elem: roxmltree::Node) -> XlsxColorScale {
        let mut scale = XlsxColorScale::default();
        for child in elem.children().filter(|n| n.is_element()) {
            if child.has_tag_name("cfvo") {
                scale.cfvos.push(Self::parse_xlsx_cfvo(child));
            } else if child.has_tag_name("color") {
                if let Some(color) = Self::parse_xlsx_cf_color(child) {
                    scale.colors.push(color);
                }
            }
        }
        scale
    }

    pub(crate) fn parse_xlsx_data_bar(elem: roxmltree::Node) -> XlsxDataBar {
        let mut bar = XlsxDataBar {
            min_length: elem.attribute("minLength").and_then(|v| v.parse().ok()),
            max_length: elem.attribute("maxLength").and_then(|v| v.parse().ok()),
            show_value: elem.attribute("showValue") != Some("0"),
            ..Default::default()
        };
        for child in elem.children().filter(|n| n.is_element()) {
            if child.has_tag_name("cfvo") {
                bar.cfvos.push(Self::parse_xlsx_cfvo(child));
            } else if child.has_tag_name("color") {
                bar.color = Self::parse_xlsx_cf_color(child);
            }
        }
        bar
    }

    pub(crate) fn parse_xlsx_icon_set(elem: roxmltree::Node) -> XlsxIconSet {
        let mut set = XlsxIconSet {
            icon_set: elem.attribute("iconSet").map(|v| v.to_string()),
            show_value: elem.attribute("showValue") != Some("0"),
            percent: elem.attribute("percent") == Some("1"),
            reverse: elem.attribute("reverse") == Some("1"),
            ..Default::default()
        };
        for child in elem.children().filter(|n| n.is_element()) {
            if child.has_tag_name("cfvo") {
                set.cfvos.push(Self::parse_xlsx_cfvo(child));
            }
        }
        set
    }

    pub(crate) fn parse_xlsx_cell(
        &self,
        cell_elem: roxmltree::Node,
        shared_strings: &[String],
    ) -> Result<XlsxCell> {
        let r = cell_elem.attribute("r").unwrap_or("").to_string();
        let s: Option<u32> = cell_elem.attribute("s").and_then(|s| s.parse().ok());

        let t_attr = cell_elem.attribute("t");
        let cell_type = if let Some(t) = t_attr {
            match t {
                "s" => CellType::S,
                "str" => CellType::Str,
                "b" => CellType::B,
                "e" => CellType::E,
                "d" => CellType::D,
                "inlineStr" => CellType::InlineStr,
                _ => CellType::N,
            }
        } else {
            CellType::N
        };

        let mut v = String::new();
        if let Some(v_elem) = cell_elem.descendants().find(|n| n.has_tag_name("v")) {
            v = v_elem.text().unwrap_or("").to_string();
        }

        // Inline strings carry their content in <is><t>, not <v>.
        if v.is_empty() && cell_type == CellType::InlineStr {
            if let Some(is_t) = cell_elem
                .descendants()
                .find(|n| n.has_tag_name("is"))
                .and_then(|is| is.descendants().find(|n| n.has_tag_name("t")))
            {
                v = is_t.text().unwrap_or("").to_string();
            }
        }

        // Resolve shared string index to actual value
        if cell_type == CellType::S {
            if let Ok(idx) = v.parse::<usize>() {
                if idx < shared_strings.len() {
                    v = shared_strings[idx].clone();
                }
            }
        }

        let f = cell_elem
            .descendants()
            .find(|n| n.has_tag_name("f"))
            .and_then(|n| n.text().map(|t| t.to_string()));

        Ok(XlsxCell {
            r,
            t: cell_type,
            v,
            s,
            f,
        })
    }

    pub(crate) fn parse_xlsx_styles(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<XlsxStyles> {
        if archive.by_name("xl/styles.xml").is_err() {
            return Ok(XlsxStyles::default());
        }

        let xml = self.read_zip_entry(archive, "xl/styles.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid styles.xml: {}", e),
        })?;

        let mut styles = XlsxStyles::default();

        // Parse number formats (scoped to <numFmts>: the <numFmt> entries
        // inside <dxf> differential formats must not leak into the shared
        // numFmt table).
        if let Some(num_fmts_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("numFmts") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for num_fmt_elem in num_fmts_elem.children() {
                if num_fmt_elem.has_tag_name("numFmt")
                    && num_fmt_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let (Some(num_fmt_id), Some(format_code)) = (
                        num_fmt_elem.attribute("numFmtId"),
                        num_fmt_elem.attribute("formatCode"),
                    ) {
                        if let Ok(num_fmt_id_parsed) = num_fmt_id.parse::<u32>() {
                            styles.num_fmts.push(XlsxNumFmt {
                                num_fmt_id: num_fmt_id_parsed,
                                format_code: format_code.to_string(),
                            });
                        }
                    }
                }
            }
        }

        // Parse fonts (scoped to <fonts>; fonts inside <dxf> differential
        // formats belong to the dxf table below).
        if let Some(fonts_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("fonts") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for font_elem in fonts_elem.children() {
                if font_elem.has_tag_name("font")
                    && font_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    styles.fonts.push(Self::parse_xlsx_font(font_elem));
                }
            }
        }

        // Parse fills (scoped to <fills> for the same dxf reason).
        if let Some(fills_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("fills") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for fill_elem in fills_elem.children() {
                if fill_elem.has_tag_name("fill")
                    && fill_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    styles.fills.push(Self::parse_xlsx_fill(fill_elem));
                }
            }
        }

        // Parse borders (scoped to <borders> for the same dxf reason).
        if let Some(borders_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("borders") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for border_elem in borders_elem.children() {
                if border_elem.has_tag_name("border")
                    && border_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    styles.borders.push(self.parse_xlsx_border(border_elem));
                }
            }
        }

        // Parse cell style XFs
        for xf_elem in doc.descendants() {
            if xf_elem.has_tag_name("xf") && xf_elem.tag_name().namespace() == Some(Self::S_NS) {
                // Check if this is a cellStyleXf (has apply* attributes)
                let mut has_apply_attrs = false;
                for attr in [
                    "applyNumberFormat",
                    "applyFont",
                    "applyFill",
                    "applyBorder",
                    "applyAlignment",
                    "applyProtection",
                ] {
                    if xf_elem.attribute(attr) == Some("1") {
                        has_apply_attrs = true;
                        break;
                    }
                }

                if has_apply_attrs {
                    let mut xf = XlsxCellStyleXf::default();

                    if let Some(num_fmt_id) = xf_elem.attribute("numFmtId") {
                        xf.num_fmt_id = num_fmt_id.parse().ok();
                        xf.apply_number_format = true;
                    }
                    if let Some(font_id) = xf_elem.attribute("fontId") {
                        xf.font_id = font_id.parse().ok();
                        xf.apply_font = true;
                    }
                    if let Some(fill_id) = xf_elem.attribute("fillId") {
                        xf.fill_id = fill_id.parse().ok();
                        xf.apply_fill = true;
                    }
                    if let Some(border_id) = xf_elem.attribute("borderId") {
                        xf.border_id = border_id.parse().ok();
                        xf.apply_border = true;
                    }

                    styles.cell_style_xfs.push(xf);
                } else {
                    // This is a cellXf
                    let mut xf = XlsxCellXf::default();

                    if let Some(num_fmt_id) = xf_elem.attribute("numFmtId") {
                        xf.num_fmt_id = num_fmt_id.parse().ok();
                    }
                    if let Some(font_id) = xf_elem.attribute("fontId") {
                        xf.font_id = font_id.parse().ok();
                    }
                    if let Some(fill_id) = xf_elem.attribute("fillId") {
                        xf.fill_id = fill_id.parse().ok();
                    }
                    if let Some(border_id) = xf_elem.attribute("borderId") {
                        xf.border_id = border_id.parse().ok();
                    }

                    // Parse alignment
                    if let Some(alignment_elem) =
                        xf_elem.children().find(|c| c.has_tag_name("alignment"))
                    {
                        xf.alignment = Some(self.parse_xlsx_alignment(alignment_elem));
                    }

                    // Parse protection
                    if let Some(protection_elem) =
                        xf_elem.children().find(|c| c.has_tag_name("protection"))
                    {
                        xf.protection = Some(self.parse_xlsx_protection(protection_elem));
                    }

                    styles.cell_xfs.push(xf);
                }
            }
        }

        // Parse dxfs (CT_Dxfs): differential formats referenced by
        // conditional-format rules via dxfId. Each record is a style delta
        // (font / numFmt / fill / alignment / border / protection).
        if let Some(dxfs_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("dxfs") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for dxf_elem in dxfs_elem.children() {
                if !dxf_elem.has_tag_name("dxf")
                    || dxf_elem.tag_name().namespace() != Some(Self::S_NS)
                {
                    continue;
                }
                let mut dxf = XlsxDxf::default();
                for child in dxf_elem.children().filter(|n| n.is_element()) {
                    match child.tag_name().name() {
                        "font" => dxf.font = Some(Self::parse_xlsx_font(child)),
                        "numFmt" => {
                            dxf.num_fmt = Some(XlsxNumFmt {
                                num_fmt_id: child
                                    .attribute("numFmtId")
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or(0),
                                format_code: child
                                    .attribute("formatCode")
                                    .unwrap_or_default()
                                    .to_string(),
                            });
                        }
                        "fill" => dxf.fill = Some(Self::parse_xlsx_fill(child)),
                        "alignment" => dxf.alignment = Some(self.parse_xlsx_alignment(child)),
                        "border" => dxf.border = Some(self.parse_xlsx_border(child)),
                        "protection" => dxf.protection = Some(self.parse_xlsx_protection(child)),
                        _ => {}
                    }
                }
                styles.dxfs.push(dxf);
            }
        }

        Ok(styles)
    }

    /// A `<font>` record (shared font table and dxf deltas share the shape).
    pub(crate) fn parse_xlsx_font(elem: roxmltree::Node) -> XlsxFont {
        let mut font = XlsxFont::default();
        for child in elem.children() {
            if child.has_tag_name("name") {
                font.name = child.text().map(|t| t.to_string());
            } else if child.has_tag_name("sz") {
                font.sz = child.text().and_then(|t| t.parse::<f64>().ok());
            } else if child.has_tag_name("b") {
                font.b = true;
            } else if child.has_tag_name("i") {
                font.i = true;
            } else if child.has_tag_name("u") {
                font.u = child.text().map(|t| t.to_string());
            } else if child.has_tag_name("strike") {
                font.strike = true;
            } else if child.has_tag_name("color") {
                font.color = child.attribute("rgb").map(|c| c.to_string());
            }
        }
        font
    }

    /// A `<fill>` record (pattern fill with fg/bg color children).
    pub(crate) fn parse_xlsx_fill(elem: roxmltree::Node) -> XlsxFill {
        let mut fill = XlsxFill::default();
        for child in elem.children() {
            if child.has_tag_name("patternFill") {
                fill.pattern_type = child.attribute("patternType").map(|p| p.to_string());
                if let Some(fg_color) = child.children().find(|c| c.has_tag_name("fgColor")) {
                    fill.fg_color = fg_color.attribute("rgb").map(|c| c.to_string());
                }
                if let Some(bg_color) = child.children().find(|c| c.has_tag_name("bgColor")) {
                    fill.bg_color = bg_color.attribute("rgb").map(|c| c.to_string());
                }
            }
        }
        fill
    }

    /// A `<border>` record.
    pub(crate) fn parse_xlsx_border(&self, elem: roxmltree::Node) -> XlsxBorder {
        let mut border = XlsxBorder::default();
        for child in elem.children() {
            if child.has_tag_name("left") {
                border.left = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("right") {
                border.right = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("top") {
                border.top = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("bottom") {
                border.bottom = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("diagonal") {
                border.diagonal = Some(self.parse_xlsx_border_side(child));
            }
        }
        border
    }

    pub(crate) fn parse_xlsx_border_side(&self, elem: roxmltree::Node) -> XlsxBorderSide {
        XlsxBorderSide {
            style: elem.attribute("style").map(|s| s.to_string()),
            color: elem
                .children()
                .find(|c| c.has_tag_name("color"))
                .and_then(|c| c.attribute("rgb").map(|s| s.to_string())),
        }
    }

    pub(crate) fn parse_xlsx_alignment(&self, elem: roxmltree::Node) -> XlsxAlignment {
        XlsxAlignment {
            horizontal: elem.attribute("horizontal").map(|s| s.to_string()),
            vertical: elem.attribute("vertical").map(|s| s.to_string()),
            text_rotation: elem.attribute("textRotation").and_then(|r| r.parse().ok()),
            wrap_text: elem.attribute("wrapText") == Some("1"),
            indent: elem.attribute("indent").and_then(|i| i.parse().ok()),
            shrink_to_fit: elem.attribute("shrinkToFit") == Some("1"),
        }
    }

    pub(crate) fn parse_xlsx_protection(&self, elem: roxmltree::Node) -> XlsxProtection {
        XlsxProtection {
            locked: elem.attribute("locked") != Some("0"),
            hidden: elem.attribute("hidden") == Some("1"),
        }
    }

    pub(crate) fn parse_xlsx_defined_names(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<XlsxDefinedName>> {
        if archive.by_name("xl/workbook.xml").is_err() {
            return Ok(Vec::new());
        }

        let xml = self.read_zip_entry(archive, "xl/workbook.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid workbook.xml: {}", e),
        })?;

        let mut defined_names = Vec::new();

        for defined_name_elem in doc.descendants() {
            if defined_name_elem.has_tag_name("definedName")
                && defined_name_elem.tag_name().namespace() == Some(Self::S_NS)
            {
                let name = defined_name_elem
                    .attribute("name")
                    .unwrap_or("")
                    .to_string();
                let ref_range = defined_name_elem.text().unwrap_or("").to_string();
                let comment = defined_name_elem
                    .attribute("comment")
                    .map(|c| c.to_string());

                if !name.is_empty() && !ref_range.is_empty() {
                    defined_names.push(XlsxDefinedName {
                        name,
                        ref_range,
                        comment,
                    });
                }
            }
        }

        Ok(defined_names)
    }
}

/// Path of the rels part that belongs to a worksheet part
/// (`xl/worksheets/sheet1.xml` -> `xl/worksheets/_rels/sheet1.xml.rels`).
fn worksheet_rels_path(worksheet_path: &str) -> String {
    match worksheet_path.rsplit_once('/') {
        Some((dir, file)) => format!("{}/_rels/{}.rels", dir, file),
        None => format!("_rels/{}.rels", worksheet_path),
    }
}
