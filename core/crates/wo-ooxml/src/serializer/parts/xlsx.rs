//! `xl/*` - workbook, sheets, shared strings, styles, rels (SpreadsheetML).

use std::io::{Cursor, Write as IoWrite};

use crate::model::*;
use crate::serializer::OoxmlSerializer;

use super::charts::*;
use crate::serializer::escape_xml;

impl OoxmlSerializer {
    /// Serialize an XlsxWorkbook to XLSX bytes (ZIP archive).
    pub fn serialize_xlsx(&self, wb: &XlsxWorkbook) -> Result<Vec<u8>, anyhow::Error> {
        self.write_xlsx_zip(wb, &[], &[])
    }

    /// Serialize a workbook plus its typed chart parts (ORM-06): the
    /// `xl/charts/chartN.xml` parts are regenerated from the typed graph —
    /// with their content-type overrides and workbook relationships — so a
    /// chart survives a round trip without byte-bag passthrough.
    pub fn serialize_xlsx_with_charts(
        &self,
        wb: &XlsxWorkbook,
        charts: &[XlsxChartPart],
    ) -> Result<Vec<u8>, anyhow::Error> {
        self.write_xlsx_zip(wb, charts, &[])
    }

    /// Serialize a whole parsed book (workbook model + chart parts +
    /// rich values).
    pub fn serialize_xlsx_book(&self, book: &XlsxBook) -> Result<Vec<u8>, anyhow::Error> {
        self.write_xlsx_zip(&book.workbook, &book.charts, &book.rich_values)
    }

    pub(crate) fn write_xlsx_zip(
        &self,
        wb: &XlsxWorkbook,
        charts: &[XlsxChartPart],
        rich_values: &[XlsxRichValue],
    ) -> Result<Vec<u8>, anyhow::Error> {
        let buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);

        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        // 1. [Content_Types].xml
        let content_types = self.build_xlsx_content_types(wb, charts, rich_values);
        zip.start_file("[Content_Types].xml", options)?;
        zip.write_all(content_types.as_bytes())?;

        // 2. _rels/.rels
        let rels = self.build_xlsx_root_rels();
        zip.start_file("_rels/.rels", options)?;
        zip.write_all(rels.as_bytes())?;

        // 3. xl/workbook.xml
        let wb_xml = self.build_xlsx_workbook_xml(wb);
        zip.start_file("xl/workbook.xml", options)?;
        zip.write_all(wb_xml.as_bytes())?;

        // 4. xl/_rels/workbook.xml.rels
        let wb_rels = self.build_xlsx_workbook_rels(wb, charts);
        zip.start_file("xl/_rels/workbook.xml.rels", options)?;
        zip.write_all(wb_rels.as_bytes())?;

        // 5. Each worksheet (+ a per-sheet rels part when it carries
        //    external hyperlink relationships — ORM-06).
        for (i, sheet) in wb.sheets.iter().enumerate() {
            let sheet_path = format!("xl/worksheets/sheet{}.xml", i + 1);
            let link_rids = xlsx_hyperlink_rids(sheet);
            let sheet_xml = self.build_xlsx_sheet_xml(sheet, &link_rids);
            zip.start_file(&sheet_path, options)?;
            zip.write_all(sheet_xml.as_bytes())?;

            if link_rids.iter().any(|(rid, _)| !rid.is_empty()) {
                let rels_path = format!("xl/worksheets/_rels/sheet{}.xml.rels", i + 1);
                let rels_xml = self.build_xlsx_sheet_rels(&link_rids);
                zip.start_file(&rels_path, options)?;
                zip.write_all(rels_xml.as_bytes())?;
            }
        }

        // 5b. The typed chart parts (ORM-06): regenerated chartN.xml.
        for (i, chart) in charts.iter().enumerate() {
            let path = if chart.path.is_empty() {
                format!("xl/charts/chart{}.xml", i + 1)
            } else {
                chart.path.clone()
            };
            let chart_xml = self.build_xlsx_chart_xml(chart);
            zip.start_file(&path, options)?;
            zip.write_all(chart_xml.as_bytes())?;
        }

        // 5c. xl/richData/richValue.xml (ORM-06): regenerated rich values.
        if !rich_values.is_empty() {
            let rv_xml = self.build_xlsx_rich_values_xml(rich_values);
            zip.start_file("xl/richData/richValue.xml", options)?;
            zip.write_all(rv_xml.as_bytes())?;
        }

        // 6. xl/sharedStrings.xml
        if !wb.shared_strings.is_empty() {
            let ss_xml = self.build_xlsx_shared_strings(&wb.shared_strings);
            zip.start_file("xl/sharedStrings.xml", options)?;
            zip.write_all(ss_xml.as_bytes())?;
        }

        // 7. xl/styles.xml
        let styles_xml = self.build_xlsx_styles_xml(&wb.styles);
        zip.start_file("xl/styles.xml", options)?;
        zip.write_all(styles_xml.as_bytes())?;

        // 8. xl/theme/theme1.xml
        let theme_xml = self.build_xlsx_theme_xml();
        zip.start_file("xl/theme/theme1.xml", options)?;
        zip.write_all(theme_xml.as_bytes())?;

        // 9. docProps/core.xml
        let core_xml = self.build_core_properties(&CoreProperties::default());
        zip.start_file("docProps/core.xml", options)?;
        zip.write_all(core_xml.as_bytes())?;

        let result = zip.finish()?;
        Ok(result.into_inner())
    }

    // --- XLSX helpers ---

    pub(crate) fn build_xlsx_content_types(
        &self,
        wb: &XlsxWorkbook,
        charts: &[XlsxChartPart],
        rich_values: &[XlsxRichValue],
    ) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
  <Override PartName="/xl/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>"#,
        );
        for i in 1..=wb.sheets.len() {
            xml.push_str(&format!(
                r#"
  <Override PartName="/xl/worksheets/sheet{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
                i
            ));
        }
        if !wb.shared_strings.is_empty() {
            xml.push_str(r#"
  <Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#);
        }
        // ORM-06: the regenerated chart parts.
        for (i, chart) in charts.iter().enumerate() {
            let part = if chart.path.is_empty() {
                format!("/xl/charts/chart{}.xml", i + 1)
            } else {
                format!("/{}", chart.path)
            };
            xml.push_str(&format!(
                r#"
  <Override PartName="{}" ContentType="{}"/>"#,
                escape_xml(&part),
                XLSX_CHART_CONTENT_TYPE
            ));
        }
        // ORM-06: the regenerated rich-value part.
        if !rich_values.is_empty() {
            xml.push_str(&format!(
                r#"
  <Override PartName="/xl/richData/richValue.xml" ContentType="{}"/>"#,
                XLSX_RICH_VALUE_CONTENT_TYPE
            ));
        }
        xml.push_str("\n</Types>");
        xml
    }

    /// Regenerate `xl/richData/richValue.xml` (ORM-06) from the typed
    /// rich-value records: one `<rv>` per payload, each with its blob
    /// index (`rvb`) and structured key/value records (`rvc`).
    pub(crate) fn build_xlsx_rich_values_xml(&self, rich_values: &[XlsxRichValue]) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<richValueRoot xmlns="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata">"#,
        );
        for rv in rich_values {
            xml.push_str("\n  <rv>");
            if let Some(blob) = rv.blob {
                xml.push_str(&format!("\n    <rvb>{}</rvb>", blob));
            }
            for rec in &rv.records {
                let mut attrs = String::new();
                if let Some(t) = rec.t {
                    attrs.push_str(&format!(" t=\"{}\"", t));
                }
                if let Some(ref v) = rec.v {
                    attrs.push_str(&format!(" v=\"{}\"", escape_xml(v)));
                }
                xml.push_str(&format!("\n    <rvc{} />", attrs));
            }
            xml.push_str("\n  </rv>");
        }
        xml.push_str("\n</richValueRoot>");
        xml
    }

    pub(crate) fn build_xlsx_root_rels(&self) -> String {
        String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        )
    }

    pub(crate) fn build_xlsx_workbook_xml(&self, wb: &XlsxWorkbook) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        );

        // ORM-06: fileSharing precedes workbookPr in schema order.
        if let Some(ref fs) = wb.properties.file_sharing {
            xml.push_str("\n  <fileSharing");
            if fs.read_only_recommended == Some(true) {
                xml.push_str(r#" readOnlyRecommended="1""#);
            }
            if let Some(ref user) = fs.user_name {
                xml.push_str(&format!(r#" userName="{}""#, escape_xml(user)));
            }
            if let Some(ref stamp) = fs.create_date_time_stamp {
                xml.push_str(&format!(r#" createDateTimeStamp="{}""#, escape_xml(stamp)));
            }
            xml.push_str("/>");
        }

        // workbookPr
        xml.push_str(
            r#"
  <workbookPr date1904=""#,
        );
        xml.push_str(if wb.properties.date_1904 { "1" } else { "0" });
        xml.push_str("\"/>");

        // ORM-06: workbookProtection — the workbook keeps its lock flags
        // and password hash across a round trip (no silent unlock).
        if let Some(ref prot) = wb.properties.workbook_protection {
            xml.push_str("\n  <workbookProtection");
            if prot.lock_structure == Some(true) {
                xml.push_str(r#" lockStructure="1""#);
            }
            if prot.lock_windows == Some(true) {
                xml.push_str(r#" lockWindows="1""#);
            }
            if prot.lock_revision == Some(true) {
                xml.push_str(r#" lockRevision="1""#);
            }
            if let Some(ref pw) = prot.workbook_password {
                xml.push_str(&format!(r#" workbookPassword="{}""#, escape_xml(pw)));
            }
            if let Some(crc) = prot.workbook_password_crc {
                xml.push_str(&format!(r#" workbookPasswordCRC="{}""#, crc));
            }
            if let Some(ref alg) = prot.algorithm_name {
                xml.push_str(&format!(r#" algorithmName="{}""#, escape_xml(alg)));
            }
            if let Some(ref hash) = prot.hash_value {
                xml.push_str(&format!(r#" hashValue="{}""#, escape_xml(hash)));
            }
            if let Some(ref salt) = prot.salt_value {
                xml.push_str(&format!(r#" saltValue="{}""#, escape_xml(salt)));
            }
            if let Some(spins) = prot.spin_count {
                xml.push_str(&format!(r#" spinCount="{}""#, spins));
            }
            xml.push_str("/>");
        }

        // bookViews
        xml.push_str(
            r#"
  <bookViews>
    <workbookView "#,
        );
        if let Some(ref view) = wb.properties.view {
            xml.push_str(&format!(r#"view="{}" "#, escape_xml(view)));
        }
        if let Some(tab) = wb.properties.active_tab {
            xml.push_str(&format!(r#"activeTab="{}" "#, tab));
        }
        xml.push_str(
            r#"xWindow="0" yWindow="0" windowWidth="19200" windowHeight="12480"/>
  </bookViews>"#,
        );

        // sheets
        xml.push_str(
            r#"
  <sheets>"#,
        );
        for (i, sheet) in wb.sheets.iter().enumerate() {
            let state_attr = match sheet.state {
                SheetState::Visible => String::new(),
                SheetState::Hidden => r#" state="hidden""#.to_string(),
                SheetState::VeryHidden => r#" state="veryHidden""#.to_string(),
            };
            xml.push_str(&format!(
                r#"
    <sheet name="{}" sheetId="{}" r:id="rId{}"{} />"#,
                escape_xml(&sheet.name),
                sheet.sheet_id,
                i + 1,
                state_attr,
            ));
        }
        xml.push_str(
            r#"
  </sheets>"#,
        );

        // definedNames
        if !wb.defined_names.is_empty() {
            xml.push_str(
                r#"
  <definedNames>"#,
            );
            for dn in &wb.defined_names {
                xml.push_str(&format!(
                    r#"
    <definedName name="{}""#,
                    escape_xml(&dn.name),
                ));
                if let Some(ref comment) = dn.comment {
                    xml.push_str(&format!(r#" comment="{}""#, escape_xml(comment)));
                }
                xml.push_str(&format!(r#">{}</definedName>"#, escape_xml(&dn.ref_range)));
            }
            xml.push_str(
                r#"
  </definedNames>"#,
            );
        }

        xml.push_str("\n</workbook>");
        xml
    }

    pub(crate) fn build_xlsx_workbook_rels(
        &self,
        wb: &XlsxWorkbook,
        charts: &[XlsxChartPart],
    ) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        let mut rel_id = 1u32;
        for i in 1..=wb.sheets.len() {
            xml.push_str(&format!(
                r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{}.xml"/>"#,
                rel_id, i,
            ));
            rel_id += 1;
        }
        if !wb.shared_strings.is_empty() {
            xml.push_str(&format!(
                r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#,
                rel_id,
            ));
            rel_id += 1;
        }
        xml.push_str(&format!(
            r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
            rel_id,
        ));
        rel_id += 1;
        xml.push_str(&format!(
            r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#,
            rel_id,
        ));
        rel_id += 1;
        // ORM-06: chart parts stay reachable in the regenerated package —
        // each chart gets a workbook-level relationship to its part.
        for (i, chart) in charts.iter().enumerate() {
            let target = if chart.path.is_empty() {
                format!("charts/chart{}.xml", i + 1)
            } else {
                chart
                    .path
                    .strip_prefix("xl/")
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| chart.path.clone())
            };
            xml.push_str(&format!(
                r#"
  <Relationship Id="rId{}" Type="{}" Target="{}"/>"#,
                rel_id,
                XLSX_CHART_REL_TYPE,
                escape_xml(&target),
            ));
            rel_id += 1;
        }
        xml.push_str("\n</Relationships>");
        xml
    }

    pub(crate) fn build_xlsx_sheet_xml(
        &self,
        sheet: &XlsxSheet,
        link_rids: &[(String, String)],
    ) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
           xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        );

        // sheetPr
        let has_sheet_pr = sheet.properties.tab_color.is_some()
            || sheet.properties.outline_level.is_some()
            || sheet.properties.zoom_scale.is_some()
            || sheet.properties.zoom_scale_normal.is_some()
            || sheet.properties.zoom_scale_page_layout_view.is_some()
            || sheet.properties.workbook_view_id.is_some();
        if has_sheet_pr {
            xml.push_str(
                r#"
  <sheetPr>"#,
            );
            if let Some(ref color) = sheet.properties.tab_color {
                xml.push_str(&format!(r#"<tabColor rgb="{}"/>"#, escape_xml(color)));
            }
            if let Some(level) = sheet.properties.outline_level {
                xml.push_str(&format!(r#"<outlinePr summaryBelow="{}"/>"#, level));
            }
            // pageSetUpPr / zoom is expressed via sheetViews, handle via sheetViews below
            xml.push_str(
                r#"
  </sheetPr>"#,
            );
        }

        // sheetViews
        xml.push_str(
            r#"
  <sheetViews>
    <sheetView workbookViewId="0""#,
        );
        if let Some(zoom) = sheet.properties.zoom_scale {
            xml.push_str(&format!(r#" zoomScale="{}""#, zoom));
        }
        if let Some(zoom_normal) = sheet.properties.zoom_scale_normal {
            xml.push_str(&format!(r#" zoomScaleNormal="{}""#, zoom_normal));
        }
        if let Some(zoom_page) = sheet.properties.zoom_scale_page_layout_view {
            xml.push_str(&format!(r#" zoomScalePageLayoutView="{}""#, zoom_page));
        }
        xml.push_str(
            r#" tabSelected="0">
    </sheetView>
  </sheetViews>"#,
        );

        // cols
        if !sheet.cols.is_empty() {
            xml.push_str(
                r#"
  <cols>"#,
            );
            for col in &sheet.cols {
                xml.push_str(&format!(
                    r#"
    <col min="{}" max="{}""#,
                    col.min, col.max,
                ));
                if let Some(w) = col.width {
                    xml.push_str(&format!(r#" width="{}""#, w));
                }
                if col.custom_width {
                    xml.push_str(r#" customWidth="1""#);
                }
                if col.hidden {
                    xml.push_str(r#" hidden="1""#);
                }
                if col.best_fit {
                    xml.push_str(r#" bestFit="1""#);
                }
                if let Some(s) = col.style {
                    xml.push_str(&format!(r#" style="{}""#, s));
                }
                xml.push_str("/>");
            }
            xml.push_str(
                r#"
  </cols>"#,
            );
        }

        // sheetData
        xml.push_str(
            r#"
  <sheetData>"#,
        );
        for row in &sheet.rows {
            xml.push_str(&format!(
                r#"
    <row r="{}""#,
                row.r,
            ));
            if let Some(ht) = row.ht {
                xml.push_str(&format!(r#" ht="{}" customHeight="1""#, ht));
            }
            if row.hidden {
                xml.push_str(r#" hidden="1""#);
            }
            if let Some(span) = &row.spans {
                xml.push_str(&format!(r#" spans="{}""#, span));
            }
            if let Some(s) = row.s {
                xml.push_str(&format!(r#" s="{}" customFormat="1""#, s));
            }
            xml.push('>');
            for cell in &row.cells {
                // ORM-06: dynamic-array / rich-value cell attributes. The
                // typed model keeps these at sheet level (keyed by cell
                // ref) so the plain XlsxCell rows stay untouched.
                let dyn_array = sheet
                    .properties
                    .dynamic_arrays
                    .iter()
                    .find(|da| da.cell_ref == cell.r);
                let rich_ref = sheet
                    .properties
                    .rich_value_refs
                    .iter()
                    .find(|rv| rv.cell_ref == cell.r);
                xml.push_str(&format!(
                    r#"
      <c r="{}""#,
                    cell.r,
                ));
                if let Some(da) = dyn_array {
                    if let Some(cm) = da.cm {
                        xml.push_str(&format!(r#" cm="{}""#, cm));
                    }
                }
                if let Some(rv) = rich_ref {
                    xml.push_str(&format!(r#" vm="{}""#, rv.vm));
                }
                // Cell type attribute
                let type_attr = match cell.t {
                    CellType::S => "t=\"s\"",
                    CellType::Str => "t=\"str\"",
                    CellType::B => "t=\"b\"",
                    CellType::E => "t=\"e\"",
                    CellType::D => "t=\"d\"",
                    CellType::InlineStr => "t=\"inlineStr\"",
                    CellType::N => "",
                };
                if !type_attr.is_empty() {
                    xml.push_str(&format!(" {}", type_attr));
                }
                if let Some(s) = cell.s {
                    xml.push_str(&format!(r#" s="{}""#, s));
                }

                // Formula (+ dynamic-array spill attributes, ORM-06).
                if let Some(ref f) = cell.f {
                    xml.push_str(
                        r#">
        <f"#,
                    );
                    if let Some(da) = dyn_array {
                        if da.aca {
                            xml.push_str(r#" aca="1""#);
                        }
                        xml.push_str(r#" t="array""#);
                        if let Some(ref span) = da.ref_range {
                            xml.push_str(&format!(r#" ref="{}""#, escape_xml(span)));
                        }
                    }
                    xml.push_str(&format!(">{}</f>", escape_xml(f)));
                } else {
                    xml.push('>');
                }

                // Value
                match cell.t {
                    CellType::InlineStr => {
                        xml.push_str(&format!(
                            r#"
        <is><t xml:space="preserve">{}</t></is>"#,
                            escape_xml(&cell.v)
                        ));
                    }
                    _ => {
                        xml.push_str(&format!(
                            r#"
        <v>{}</v>"#,
                            escape_xml(&cell.v)
                        ));
                    }
                }

                xml.push_str(
                    r#"
      </c>"#,
                );
            }
            xml.push_str(
                r#"
    </row>"#,
            );
        }
        xml.push_str(
            r#"
  </sheetData>"#,
        );

        // mergeCells
        if !sheet.merges.is_empty() {
            xml.push_str(&format!(
                r#"
  <mergeCells count="{}">"#,
                sheet.merges.len(),
            ));
            for m in &sheet.merges {
                xml.push_str(&format!(
                    r#"
    <mergeCell ref="{}"/>"#,
                    escape_xml(&m.ref_range),
                ));
            }
            xml.push_str(
                r#"
  </mergeCells>"#,
            );
        }

        // conditional formatting (ORM-06: colorScale / dataBar / iconSet
        // + the attribute-only rule kinds; schema order puts the blocks
        // after mergeCells and before dataValidations/hyperlinks)
        for cf in &sheet.properties.conditional_formatting {
            if cf.rules.is_empty() {
                continue;
            }
            xml.push_str(&format!(
                r#"
  <conditionalFormatting sqref="{}">"#,
                escape_xml(&cf.sqref),
            ));
            for rule in &cf.rules {
                xml.push_str(&format!(
                    r#"
    <cfRule type="{}""#,
                    escape_xml(&rule.rule_type),
                ));
                if let Some(dxf_id) = rule.dxf_id {
                    xml.push_str(&format!(r#" dxfId="{}""#, dxf_id));
                }
                if let Some(priority) = rule.priority {
                    xml.push_str(&format!(r#" priority="{}""#, priority));
                }
                if rule.stop_if_true {
                    xml.push_str(r#" stopIfTrue="1""#);
                }
                if let Some(ref op) = rule.operator {
                    xml.push_str(&format!(r#" operator="{}""#, escape_xml(op)));
                }
                if let Some(ref text) = rule.text {
                    xml.push_str(&format!(r#" text="{}""#, escape_xml(text)));
                }
                if let Some(ref period) = rule.time_period {
                    xml.push_str(&format!(r#" timePeriod="{}""#, escape_xml(period)));
                }
                if let Some(rank) = rule.rank {
                    xml.push_str(&format!(r#" rank="{}""#, rank));
                }
                if let Some(percent) = rule.percent {
                    xml.push_str(&format!(
                        r#" percent="{}""#,
                        if percent { "1" } else { "0" }
                    ));
                }
                if let Some(bottom) = rule.bottom {
                    xml.push_str(&format!(r#" bottom="{}""#, if bottom { "1" } else { "0" }));
                }
                if let Some(above) = rule.above_average {
                    xml.push_str(&format!(
                        r#" aboveAverage="{}""#,
                        if above { "1" } else { "0" }
                    ));
                }
                if rule.formulas.is_empty() && matches!(rule.kind, XlsxConditionalFormatKind::Plain)
                {
                    xml.push_str("/>");
                    continue;
                }
                xml.push('>');
                match &rule.kind {
                    XlsxConditionalFormatKind::ColorScale(scale) => {
                        xml.push_str("\n      <colorScale>");
                        for cfvo in &scale.cfvos {
                            Self::push_xlsx_cfvo(&mut xml, cfvo);
                        }
                        for color in &scale.colors {
                            Self::push_xlsx_cf_color(&mut xml, color);
                        }
                        xml.push_str("\n      </colorScale>");
                    }
                    XlsxConditionalFormatKind::DataBar(bar) => {
                        xml.push_str("\n      <dataBar");
                        if let Some(v) = bar.min_length {
                            xml.push_str(&format!(r#" minLength="{}""#, v));
                        }
                        if let Some(v) = bar.max_length {
                            xml.push_str(&format!(r#" maxLength="{}""#, v));
                        }
                        if !bar.show_value {
                            xml.push_str(r#" showValue="0""#);
                        }
                        xml.push('>');
                        for cfvo in &bar.cfvos {
                            Self::push_xlsx_cfvo(&mut xml, cfvo);
                        }
                        if let Some(ref color) = bar.color {
                            Self::push_xlsx_cf_color(&mut xml, color);
                        }
                        xml.push_str("\n      </dataBar>");
                    }
                    XlsxConditionalFormatKind::IconSet(set) => {
                        xml.push_str("\n      <iconSet");
                        if let Some(ref icon_set) = set.icon_set {
                            xml.push_str(&format!(r#" iconSet="{}""#, escape_xml(icon_set)));
                        }
                        if !set.show_value {
                            xml.push_str(r#" showValue="0""#);
                        }
                        if set.percent {
                            xml.push_str(r#" percent="1""#);
                        }
                        if set.reverse {
                            xml.push_str(r#" reverse="1""#);
                        }
                        xml.push('>');
                        for cfvo in &set.cfvos {
                            Self::push_xlsx_cfvo(&mut xml, cfvo);
                        }
                        xml.push_str("\n      </iconSet>");
                    }
                    XlsxConditionalFormatKind::Plain => {}
                }
                for formula in &rule.formulas {
                    xml.push_str(&format!(
                        r#"
      <formula>{}</formula>"#,
                        escape_xml(formula),
                    ));
                }
                xml.push_str(
                    r#"
    </cfRule>"#,
                );
            }
            xml.push_str(
                r#"
  </conditionalFormatting>"#,
            );
        }

        // hyperlinks (ORM-06: the single most common interactive feature)
        if !sheet.properties.hyperlinks.is_empty() {
            xml.push_str(&format!(
                r#"
  <hyperlinks count="{}">"#,
                sheet.properties.hyperlinks.len(),
            ));
            for (idx, hl) in sheet.properties.hyperlinks.iter().enumerate() {
                xml.push_str(&format!(
                    r#"
    <hyperlink ref="{}""#,
                    escape_xml(&hl.ref_range),
                ));
                let rid = link_rids
                    .get(idx)
                    .map(|(rid, _)| rid.as_str())
                    .filter(|rid| !rid.is_empty())
                    .or(hl.r_id.as_deref());
                if let Some(rid) = rid {
                    xml.push_str(&format!(r#" r:id="{}""#, escape_xml(rid)));
                }
                if let Some(loc) = hl.location.as_deref() {
                    xml.push_str(&format!(r#" location="{}""#, escape_xml(loc)));
                }
                if let Some(display) = hl.display.as_deref() {
                    xml.push_str(&format!(r#" display="{}""#, escape_xml(display)));
                }
                if let Some(tooltip) = hl.tooltip.as_deref() {
                    xml.push_str(&format!(r#" tooltip="{}""#, escape_xml(tooltip)));
                }
                xml.push_str("/>");
            }
            xml.push_str(
                r#"
  </hyperlinks>"#,
            );
        }

        // print model (ORM-06: pageMargins / pageSetup / headerFooter /
        // rowBreaks / colBreaks, in schema order after hyperlinks)
        let print = &sheet.properties.print;
        if let Some(pm) = &print.page_margins {
            xml.push_str(&format!(
                r#"
  <pageMargins left="{}" right="{}" top="{}" bottom="{}" header="{}" footer="{}"/>"#,
                pm.left, pm.right, pm.top, pm.bottom, pm.header, pm.footer,
            ));
        }
        if let Some(ps) = &print.page_setup {
            xml.push_str("\n  <pageSetup");
            if let Some(v) = ps.paper_size {
                xml.push_str(&format!(r#" paperSize="{}""#, v));
            }
            if let Some(ref v) = ps.orientation {
                xml.push_str(&format!(r#" orientation="{}""#, escape_xml(v)));
            }
            if let Some(v) = ps.scale {
                xml.push_str(&format!(r#" scale="{}""#, v));
            }
            if let Some(ref v) = ps.page_order {
                xml.push_str(&format!(r#" pageOrder="{}""#, escape_xml(v)));
            }
            if let Some(v) = ps.fit_to_width {
                xml.push_str(&format!(r#" fitToWidth="{}""#, v));
            }
            if let Some(v) = ps.fit_to_height {
                xml.push_str(&format!(r#" fitToHeight="{}""#, v));
            }
            if let Some(v) = ps.first_page_number {
                xml.push_str(&format!(r#" firstPageNumber="{}""#, v));
            }
            if ps.use_first_page_number {
                xml.push_str(r#" useFirstPageNumber="1""#);
            }
            if ps.black_and_white {
                xml.push_str(r#" blackAndWhite="1""#);
            }
            if ps.draft {
                xml.push_str(r#" draft="1""#);
            }
            if let Some(v) = ps.horizontal_dpi {
                xml.push_str(&format!(r#" horizontalDpi="{}""#, v));
            }
            if let Some(v) = ps.vertical_dpi {
                xml.push_str(&format!(r#" verticalDpi="{}""#, v));
            }
            if let Some(v) = ps.copies {
                xml.push_str(&format!(r#" copies="{}""#, v));
            }
            if let Some(rid) = ps.r_id.as_deref() {
                xml.push_str(&format!(r#" r:id="{}""#, escape_xml(rid)));
            }
            xml.push_str("/>");
        }
        if let Some(hf) = &print.header_footer {
            xml.push_str("\n  <headerFooter");
            if hf.different_odd_even {
                xml.push_str(r#" differentOddEven="1""#);
            }
            if hf.different_first {
                xml.push_str(r#" differentFirst="1""#);
            }
            xml.push('>');
            for (tag, part) in [
                ("oddHeader", &hf.odd_header),
                ("oddFooter", &hf.odd_footer),
                ("evenHeader", &hf.even_header),
                ("evenFooter", &hf.even_footer),
                ("firstHeader", &hf.first_header),
                ("firstFooter", &hf.first_footer),
            ] {
                if let Some(text) = part.as_deref() {
                    xml.push_str(&format!("\n    <{}>{}</{}>", tag, escape_xml(text), tag));
                }
            }
            xml.push_str(
                r#"
  </headerFooter>"#,
            );
        }
        for (tag, breaks) in [
            ("rowBreaks", &print.row_breaks),
            ("colBreaks", &print.col_breaks),
        ] {
            if breaks.is_empty() {
                continue;
            }
            let manual = breaks.iter().filter(|b| b.man).count();
            xml.push_str(&format!(
                "\n  <{} count=\"{}\" manualBreakCount=\"{}\">",
                tag,
                breaks.len(),
                manual,
            ));
            for b in breaks {
                xml.push_str(&format!(
                    "\n    <brk id=\"{}\" min=\"{}\" max=\"{}\"{} />",
                    b.id,
                    b.min,
                    b.max,
                    if b.man { " man=\"1\"" } else { "" },
                ));
            }
            xml.push_str(&format!("\n  </{}>", tag));
        }

        // ORM-06: the worksheet `<metadata>` block (dynamic-array /
        // rich-value metadata records behind `c/@cm` / `c/@vm`).
        if let Some(ref meta) = sheet.properties.metadata {
            if !meta.metadata_types.is_empty()
                || !meta.cell_metadata.is_empty()
                || !meta.value_metadata.is_empty()
            {
                xml.push_str("\n  <metadata>");
                if !meta.metadata_types.is_empty() {
                    xml.push_str(&format!(
                        "\n    <metadataTypes count=\"{}\">",
                        meta.metadata_types.len()
                    ));
                    for name in &meta.metadata_types {
                        xml.push_str(&format!(
                            "\n      <metadataType name=\"{}\"/>",
                            escape_xml(name)
                        ));
                    }
                    xml.push_str("\n    </metadataTypes>");
                }
                for (tag, blocks) in [
                    ("cellMetadata", &meta.cell_metadata),
                    ("valueMetadata", &meta.value_metadata),
                ] {
                    if blocks.is_empty() {
                        continue;
                    }
                    xml.push_str(&format!("\n    <{} count=\"{}\">", tag, blocks.len()));
                    for block in blocks {
                        xml.push_str("\n      <bk>");
                        for rc in block {
                            xml.push_str(&format!(
                                "\n        <rc{}{} />",
                                rc.t.map(|t| format!(" t=\"{}\"", t)).unwrap_or_default(),
                                rc.v.map(|v| format!(" v=\"{}\"", v)).unwrap_or_default(),
                            ));
                        }
                        xml.push_str("\n      </bk>");
                    }
                    xml.push_str(&format!("\n    </{}>", tag));
                }
                xml.push_str("\n  </metadata>");
            }
        }

        xml.push_str("\n</worksheet>");
        xml
    }

    /// A CF threshold (`<cfvo type=".." val=".."/>`).
    pub(crate) fn push_xlsx_cfvo(xml: &mut String, cfvo: &XlsxCfvo) {
        xml.push_str(&format!(
            "\n        <cfvo type=\"{}\"",
            escape_xml(&cfvo.cfvo_type)
        ));
        if let Some(ref val) = cfvo.val {
            xml.push_str(&format!(r#" val="{}""#, escape_xml(val)));
        }
        if !cfvo.gte {
            xml.push_str(r#" gte="0""#);
        }
        xml.push_str("/>");
    }

    /// A CF color reference (`<color rgb|theme|indexed tint=...>`).
    pub(crate) fn push_xlsx_cf_color(xml: &mut String, color: &XlsxCfColor) {
        xml.push_str("\n        <color");
        if let Some(ref rgb) = color.rgb {
            xml.push_str(&format!(r#" rgb="{}""#, escape_xml(rgb)));
        }
        if let Some(theme) = color.theme {
            xml.push_str(&format!(r#" theme="{}""#, theme));
        }
        if let Some(indexed) = color.indexed {
            xml.push_str(&format!(r#" indexed="{}""#, indexed));
        }
        if let Some(tint) = color.tint {
            xml.push_str(&format!(r#" tint="{}""#, tint));
        }
        xml.push_str("/>");
    }

    /// A dxf font record (same shape as a `<font>` in the shared table).
    pub(crate) fn push_xlsx_dxf_font(xml: &mut String, font: &XlsxFont) {
        xml.push_str("\n      <font>");
        if let Some(ref name) = font.name {
            xml.push_str(&format!("\n        <name val=\"{}\"/>", escape_xml(name)));
        }
        if let Some(sz) = font.sz {
            xml.push_str(&format!("\n        <sz val=\"{}\"/>", sz));
        }
        if font.b {
            xml.push_str("\n        <b/>");
        }
        if font.i {
            xml.push_str("\n        <i/>");
        }
        if font.strike {
            xml.push_str("\n        <strike/>");
        }
        if let Some(ref u) = font.u {
            xml.push_str(&format!("\n        <u val=\"{}\"/>", escape_xml(u)));
        }
        if let Some(ref color) = font.color {
            xml.push_str(&format!("\n        <color rgb=\"{}\"/>", escape_xml(color)));
        }
        xml.push_str("\n      </font>");
    }

    /// A dxf fill record (colors as child elements, per CT_Dxf).
    pub(crate) fn push_xlsx_dxf_fill(xml: &mut String, fill: &XlsxFill) {
        xml.push_str("\n      <fill>");
        match fill.pattern_type.as_deref() {
            Some(pt) => {
                xml.push_str(&format!(
                    "\n        <patternFill patternType=\"{}\">",
                    escape_xml(pt)
                ));
                if let Some(ref fg) = fill.fg_color {
                    xml.push_str(&format!(
                        "\n          <fgColor rgb=\"{}\"/>",
                        escape_xml(fg)
                    ));
                }
                if let Some(ref bg) = fill.bg_color {
                    xml.push_str(&format!(
                        "\n          <bgColor rgb=\"{}\"/>",
                        escape_xml(bg)
                    ));
                }
                xml.push_str("\n        </patternFill>");
            }
            None => xml.push_str("\n        <patternFill/>"),
        }
        xml.push_str("\n      </fill>");
    }

    /// A dxf border record.
    pub(crate) fn push_xlsx_dxf_border(&self, xml: &mut String, border: &XlsxBorder) {
        xml.push_str("\n      <border>");
        for (name, side) in [
            ("left", &border.left),
            ("right", &border.right),
            ("top", &border.top),
            ("bottom", &border.bottom),
            ("diagonal", &border.diagonal),
        ] {
            self.push_border_side(xml, name, side);
        }
        xml.push_str("\n      </border>");
    }

    /// Worksheet rels part holding the external hyperlink relationships.
    pub(crate) fn build_xlsx_sheet_rels(&self, link_rids: &[(String, String)]) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        for (rid, target) in link_rids {
            if rid.is_empty() {
                continue;
            }
            xml.push_str(&format!(
                r#"
  <Relationship Id="{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="{}" TargetMode="External"/>"#,
                escape_xml(rid),
                escape_xml(target),
            ));
        }
        xml.push_str("\n</Relationships>");
        xml
    }

    /// Regenerate `xl/charts/chartN.xml` from the typed ChartSpace graph
    /// (ORM-06). All children are emitted in ECMA-376 schema order so the
    /// part stays valid and a re-parse yields the identical model.
    pub(crate) fn build_xlsx_chart_xml(&self, part: &XlsxChartPart) -> String {
        let space = &part.space;
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
              xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
              xmlns:s="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        );
        if let Some(v) = space.date_1904 {
            push_chart_bool(&mut xml, 1, "date1904", v);
        }
        if let Some(ref v) = space.lang {
            push_chart_str(&mut xml, 1, "lang", v);
        }
        if let Some(v) = space.rounded_corners {
            push_chart_bool(&mut xml, 1, "roundedCorners", v);
        }

        let chart = &space.chart;
        xml.push_str("\n  <c:chart>");
        if let Some(ref title) = chart.title {
            push_chart_title(&mut xml, 2, title);
        }
        if let Some(v) = chart.auto_title_deleted {
            push_chart_bool(&mut xml, 2, "autoTitleDeleted", v);
        }

        // c:plotArea — layout, plot groups, then axes (schema order).
        let pa = &chart.plot_area;
        xml.push_str("\n    <c:plotArea>");
        match pa.layout {
            None => xml.push_str("\n      <c:layout/>"),
            Some(ref layout) => {
                xml.push_str("\n      <c:layout>\n        <c:manualLayout>");
                for (name, v) in [
                    ("x", layout.x),
                    ("y", layout.y),
                    ("w", layout.w),
                    ("h", layout.h),
                ] {
                    if let Some(v) = v {
                        push_chart_num(&mut xml, 5, name, v);
                    }
                }
                xml.push_str("\n        </c:manualLayout>\n      </c:layout>");
            }
        }
        for plot in &pa.plots {
            push_chart_plot(&mut xml, plot);
        }
        for axis in &pa.axes {
            push_chart_axis(&mut xml, axis);
        }
        if pa.show_data_table == Some(true) {
            xml.push_str("\n      <c:dTable/>");
        }
        xml.push_str("\n    </c:plotArea>");

        if let Some(ref legend) = chart.legend {
            xml.push_str("\n    <c:legend>");
            if let Some(ref pos) = legend.position {
                push_chart_str(&mut xml, 3, "legendPos", pos);
            }
            for idx in &legend.deleted_entries {
                xml.push_str(&format!(
                    "\n      <c:legendEntry>\n        <c:idx val=\"{}\"/>\n        <c:delete val=\"1\"/>\n      </c:legendEntry>",
                    idx
                ));
            }
            if let Some(v) = legend.overlay {
                push_chart_bool(&mut xml, 3, "overlay", v);
            }
            xml.push_str("\n    </c:legend>");
        }
        if let Some(v) = chart.plot_vis_only {
            push_chart_bool(&mut xml, 2, "plotVisOnly", v);
        }
        if let Some(ref v) = chart.disp_blanks_as {
            push_chart_str(&mut xml, 2, "dispBlanksAs", v);
        }
        if let Some(v) = chart.show_dlbls_over_max {
            push_chart_bool(&mut xml, 2, "showDLblsOverMax", v);
        }
        xml.push_str("\n  </c:chart>");

        if let Some(ref ext) = space.external_data {
            xml.push_str(&format!(
                "\n  <c:externalData r:id=\"{}\">",
                escape_xml(&ext.r_id)
            ));
            if let Some(v) = ext.auto_update {
                push_chart_bool(&mut xml, 2, "autoUpdate", v);
            }
            xml.push_str("\n  </c:externalData>");
        }
        if let Some(ref print_settings) = space.print_settings {
            xml.push_str("\n  <c:printSettings>");
            if let Some(ref hf) = print_settings.header_footer {
                push_chart_header_footer(&mut xml, hf);
            }
            if let Some(ref margins) = print_settings.page_margins {
                xml.push_str(&format!(
                    "\n    <s:pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\" />",
                    margins.left, margins.right, margins.top, margins.bottom, margins.header, margins.footer
                ));
            }
            xml.push_str("\n  </c:printSettings>");
        }
        xml.push_str("\n</c:chartSpace>");
        xml
    }

    pub(crate) fn build_xlsx_shared_strings(&self, strings: &[String]) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
     count=""#,
        );
        xml.push_str(&strings.len().to_string());
        xml.push_str("\" uniqueCount=\"");
        xml.push_str(&strings.len().to_string());
        xml.push_str("\">");

        for s in strings {
            xml.push_str(&format!(
                r#"
  <si>
    <t xml:space="preserve">{}</t>
  </si>"#,
                escape_xml(s),
            ));
        }

        xml.push_str("\n</sst>");
        xml
    }

    pub(crate) fn build_xlsx_styles_xml(&self, styles: &XlsxStyles) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        );

        // numFmts
        if !styles.num_fmts.is_empty() {
            xml.push_str(&format!(
                r#"
  <numFmts count="{}">"#,
                styles.num_fmts.len(),
            ));
            for nf in &styles.num_fmts {
                xml.push_str(&format!(
                    r#"
    <numFmt numFmtId="{}" formatCode="{}"/>"#,
                    nf.num_fmt_id,
                    escape_xml(&nf.format_code),
                ));
            }
            xml.push_str(
                r#"
  </numFmts>"#,
            );
        }

        // fonts
        if !styles.fonts.is_empty() {
            xml.push_str(&format!(
                r#"
  <fonts count="{}">"#,
                styles.fonts.len(),
            ));
            for font in &styles.fonts {
                xml.push_str(
                    r#"
    <font>"#,
                );
                if let Some(ref name) = font.name {
                    xml.push_str(&format!(
                        r#"
      <name val="{}"/>"#,
                        escape_xml(name)
                    ));
                }
                if let Some(sz) = font.sz {
                    xml.push_str(&format!(
                        r#"
      <sz val="{}"/>"#,
                        sz
                    ));
                }
                if font.b {
                    xml.push_str(
                        r#"
      <b/>"#,
                    );
                }
                if font.i {
                    xml.push_str(
                        r#"
      <i/>"#,
                    );
                }
                if font.strike {
                    xml.push_str(
                        r#"
      <strike/>"#,
                    );
                }
                if let Some(ref u) = font.u {
                    xml.push_str(&format!(
                        r#"
      <u val="{}"/>"#,
                        escape_xml(u)
                    ));
                }
                if let Some(ref color) = font.color {
                    xml.push_str(&format!(
                        r#"
      <color rgb="{}"/>"#,
                        escape_xml(color)
                    ));
                }
                xml.push_str(
                    r#"
    </font>"#,
                );
            }
            xml.push_str(
                r#"
  </fonts>"#,
            );
        } else {
            // Default font (always required)
            xml.push_str(
                r#"
  <fonts count="1">
    <font>
      <sz val="11"/>
      <name val="Calibri"/>
    </font>
  </fonts>"#,
            );
        }

        // fills
        if !styles.fills.is_empty() {
            xml.push_str(&format!(
                r#"
  <fills count="{}">"#,
                styles.fills.len(),
            ));
            for fill in &styles.fills {
                xml.push_str(
                    r#"
    <fill>"#,
                );
                if let Some(ref pt) = fill.pattern_type {
                    xml.push_str(&format!(
                        r#"
      <patternFill patternType="{}""#,
                        escape_xml(pt)
                    ));
                    if let Some(ref fg) = fill.fg_color {
                        xml.push_str(&format!(r#" fgColor="{}""#, escape_xml(fg)));
                    }
                    if let Some(ref bg) = fill.bg_color {
                        xml.push_str(&format!(r#" bgColor="{}""#, escape_xml(bg)));
                    }
                    xml.push_str(r#"/>"#);
                } else {
                    xml.push_str(
                        r#"
      <patternFill patternType="none"/>"#,
                    );
                }
                xml.push_str(
                    r#"
    </fill>"#,
                );
            }
            xml.push_str(
                r#"
  </fills>"#,
            );
        } else {
            // Default fills (always required - gray125 and none)
            xml.push_str(
                r#"
  <fills count="2">
    <fill>
      <patternFill patternType="none"/>
    </fill>
    <fill>
      <patternFill patternType="gray125"/>
    </fill>
  </fills>"#,
            );
        }

        // borders
        if !styles.borders.is_empty() {
            xml.push_str(&format!(
                r#"
  <borders count="{}">"#,
                styles.borders.len(),
            ));
            for border in &styles.borders {
                xml.push_str(
                    r#"
    <border>"#,
                );
                self.push_border_side(&mut xml, "left", &border.left);
                self.push_border_side(&mut xml, "right", &border.right);
                self.push_border_side(&mut xml, "top", &border.top);
                self.push_border_side(&mut xml, "bottom", &border.bottom);
                self.push_border_side(&mut xml, "diagonal", &border.diagonal);
                xml.push_str(
                    r#"
    </border>"#,
                );
            }
            xml.push_str(
                r#"
  </borders>"#,
            );
        } else {
            // Default border (always required)
            xml.push_str(
                r#"
  <borders count="1">
    <border>
      <left/>
      <right/>
      <top/>
      <bottom/>
      <diagonal/>
    </border>
  </borders>"#,
            );
        }

        // cellStyleXfs
        if !styles.cell_style_xfs.is_empty() {
            xml.push_str(&format!(
                r#"
  <cellStyleXfs count="{}">"#,
                styles.cell_style_xfs.len(),
            ));
            for xf in &styles.cell_style_xfs {
                xml.push_str(
                    r#"
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0""#,
                );
                if xf.apply_number_format {
                    xml.push_str(r#" applyNumberFormat="1""#);
                }
                if xf.apply_font {
                    xml.push_str(r#" applyFont="1""#);
                }
                if xf.apply_fill {
                    xml.push_str(r#" applyFill="1""#);
                }
                if xf.apply_border {
                    xml.push_str(r#" applyBorder="1""#);
                }
                if xf.apply_alignment {
                    xml.push_str(r#" applyAlignment="1""#);
                }
                if xf.apply_protection {
                    xml.push_str(r#" applyProtection="1""#);
                }
                xml.push_str(r#"/>"#);
            }
            xml.push_str(
                r#"
  </cellStyleXfs>"#,
            );
        }

        // cellXfs
        if !styles.cell_xfs.is_empty() {
            xml.push_str(&format!(
                r#"
  <cellXfs count="{}">"#,
                styles.cell_xfs.len(),
            ));
            for xf in &styles.cell_xfs {
                xml.push_str(&format!(
                    r#"
    <xf numFmtId="{}" fontId="{}" fillId="{}" borderId="{}""#,
                    xf.num_fmt_id.unwrap_or(0),
                    xf.font_id.unwrap_or(0),
                    xf.fill_id.unwrap_or(0),
                    xf.border_id.unwrap_or(0),
                ));
                if xf.num_fmt_id.is_some() {
                    xml.push_str(r#" applyNumberFormat="1""#);
                }
                if xf.font_id.is_some() {
                    xml.push_str(r#" applyFont="1""#);
                }
                if xf.fill_id.is_some() {
                    xml.push_str(r#" applyFill="1""#);
                }
                if xf.border_id.is_some() {
                    xml.push_str(r#" applyBorder="1""#);
                }
                if xf.alignment.is_some() {
                    xml.push_str(r#" applyAlignment="1""#);
                }
                if xf.protection.is_some() {
                    xml.push_str(r#" applyProtection="1""#);
                }
                xml.push('>');

                // Alignment
                if let Some(ref align) = xf.alignment {
                    xml.push_str(
                        r#"
      <alignment"#,
                    );
                    if let Some(ref h) = align.horizontal {
                        xml.push_str(&format!(r#" horizontal="{}""#, escape_xml(h)));
                    }
                    if let Some(ref v) = align.vertical {
                        xml.push_str(&format!(r#" vertical="{}""#, escape_xml(v)));
                    }
                    if let Some(rot) = align.text_rotation {
                        xml.push_str(&format!(r#" textRotation="{}""#, rot));
                    }
                    if align.wrap_text {
                        xml.push_str(r#" wrapText="1""#);
                    }
                    if let Some(ind) = align.indent {
                        xml.push_str(&format!(r#" indent="{}""#, ind));
                    }
                    if align.shrink_to_fit {
                        xml.push_str(r#" shrinkToFit="1""#);
                    }
                    xml.push_str(r#"/>"#);
                }

                // Protection
                if let Some(ref prot) = xf.protection {
                    xml.push_str(&format!(
                        r#"
      <protection locked="{}" hidden="{}"/>"#,
                        if prot.locked { "1" } else { "0" },
                        if prot.hidden { "1" } else { "0" },
                    ));
                }

                xml.push_str(
                    r#"
    </xf>"#,
                );
            }
            xml.push_str(
                r#"
  </cellXfs>"#,
            );
        }

        // dxfs (differential formats referenced by conditional-format
        // rules via dxfId; schema order puts them after cellXfs)
        if !styles.dxfs.is_empty() {
            xml.push_str(&format!(
                r#"
  <dxfs count="{}">"#,
                styles.dxfs.len(),
            ));
            for dxf in &styles.dxfs {
                xml.push_str("\n    <dxf>");
                if let Some(ref font) = dxf.font {
                    Self::push_xlsx_dxf_font(&mut xml, font);
                }
                if let Some(ref num_fmt) = dxf.num_fmt {
                    xml.push_str(&format!(
                        r#"
      <numFmt numFmtId="{}" formatCode="{}"/>"#,
                        num_fmt.num_fmt_id,
                        escape_xml(&num_fmt.format_code),
                    ));
                }
                if let Some(ref fill) = dxf.fill {
                    Self::push_xlsx_dxf_fill(&mut xml, fill);
                }
                if let Some(ref align) = dxf.alignment {
                    xml.push_str("\n      <alignment");
                    if let Some(ref h) = align.horizontal {
                        xml.push_str(&format!(r#" horizontal="{}""#, escape_xml(h)));
                    }
                    if let Some(ref v) = align.vertical {
                        xml.push_str(&format!(r#" vertical="{}""#, escape_xml(v)));
                    }
                    if let Some(rot) = align.text_rotation {
                        xml.push_str(&format!(r#" textRotation="{}""#, rot));
                    }
                    if align.wrap_text {
                        xml.push_str(r#" wrapText="1""#);
                    }
                    if let Some(ind) = align.indent {
                        xml.push_str(&format!(r#" indent="{}""#, ind));
                    }
                    if align.shrink_to_fit {
                        xml.push_str(r#" shrinkToFit="1""#);
                    }
                    xml.push_str("/>");
                }
                if let Some(ref border) = dxf.border {
                    self.push_xlsx_dxf_border(&mut xml, border);
                }
                if let Some(ref prot) = dxf.protection {
                    xml.push_str(&format!(
                        r#"
      <protection locked="{}" hidden="{}"/>"#,
                        if prot.locked { "1" } else { "0" },
                        if prot.hidden { "1" } else { "0" },
                    ));
                }
                xml.push_str("\n    </dxf>");
            }
            xml.push_str(
                r#"
  </dxfs>"#,
            );
        }

        xml.push_str("\n</styleSheet>");
        xml
    }

    pub(crate) fn push_border_side(
        &self,
        xml: &mut String,
        name: &str,
        side: &Option<XlsxBorderSide>,
    ) {
        if let Some(ref s) = side {
            // Both attributes are optional in CT_BorderSide; omitting them
            // keeps an empty side parseable back to None (round-trip).
            match (s.style.as_deref(), s.color.as_deref()) {
                (None, None) => xml.push_str(&format!(
                    r#"
      <{}/>"#,
                    name,
                )),
                (style, color) => {
                    xml.push_str(&format!(
                        r#"
      <{}"#,
                        name,
                    ));
                    if let Some(st) = style {
                        xml.push_str(&format!(r#" style="{}""#, st));
                    }
                    xml.push('>');
                    // CT_BorderSide carries its color as a child element.
                    if let Some(c) = color {
                        xml.push_str(&format!(
                            r#"
        <color rgb="{}"/>"#,
                            escape_xml(c)
                        ));
                    }
                    xml.push_str(&format!(
                        r#"
      </{}>"#,
                        name,
                    ));
                }
            }
        } else {
            xml.push_str(&format!(
                r#"
      <{}/>"#,
                name,
            ));
        }
    }

    pub(crate) fn build_xlsx_theme_xml(&self) -> String {
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
         name="Office Theme">
  <a:themeElements>
    <a:clrScheme name="Office">
      <a:dk1><a:srgbClr val="000000"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Office">
      <a:majorFont>
        <a:latin typeface="Calibri Light"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="Calibri"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Office">
      <a:fillStyleLst>
        <a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>
        <a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>
        <a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
        <a:ln w="6350"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
        <a:ln w="6350"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>
        <a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>
        <a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#
            .to_string()
    }
}

/// Assign a relationship id to every externally-targeted hyperlink of a
/// sheet, in model order ("" marks hyperlinks without a relationship —
/// internal `location` links). Returns (rid, target) pairs so the sheet
/// XML and its rels part agree.
pub(crate) fn xlsx_hyperlink_rids(sheet: &XlsxSheet) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut external_count = 0usize;
    for hl in &sheet.properties.hyperlinks {
        match hl.target.as_deref() {
            Some(t) if !t.is_empty() => {
                external_count += 1;
                out.push((format!("rId{}", external_count), t.to_string()));
            }
            _ => out.push((String::new(), String::new())),
        }
    }
    out
}
