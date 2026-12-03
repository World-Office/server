pub mod commands;
pub mod control;
pub mod engine;
pub mod group;
pub mod ops;
pub mod overflow;
pub mod spec;
pub mod tabbar;

#[cfg(test)]
mod insert_tab_parity {
    //! The Insert tab must carry the controls the ONLYOFFICE golden shows at the census
    //! width (gate/oosurface oo.json, tab "ins"): Comment, Header & Footer and Page Number
    //! plus a Shape label the oosurface capture can actually see. The capture drops any
    //! label starting with "S" (the wo-local-capture.cjs filter), so the Shape control's
    //! label leads with OO's German wording ("Form (Shape)") — diff.py's canon maps it to
    //! the same key as the golden's "Form".
    use crate::ribbon::spec;
    use crate::types::Kind;

    fn ins_controls() -> Vec<&'static str> {
        let mut ids = Vec::new();
        for tab in spec::tabs().iter().filter(|t| t.id == "insert") {
            for g in &tab.groups {
                for c in &g.controls {
                    ids.push(c.id);
                }
            }
        }
        ids
    }

    fn ins_command(id: &str) -> Option<&'static str> {
        for tab in spec::tabs().iter().filter(|t| t.id == "insert") {
            for g in &tab.groups {
                for c in &g.controls {
                    if c.id == id {
                        if let Kind::Button { command, .. } = &c.kind {
                            return Some(command);
                        }
                    }
                }
            }
        }
        None
    }

    fn ins_label(id: &str) -> Option<&'static str> {
        for tab in spec::tabs().iter().filter(|t| t.id == "insert") {
            for g in &tab.groups {
                for c in &g.controls {
                    if c.id == id {
                        return Some(c.label.unwrap_or(c.id));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn insert_tab_has_oo_ins_controls() {
        let ids = ins_controls();
        for expected in [
            "insert-comment",
            "insert-header-footer",
            "insert-page-number",
        ] {
            assert!(
                ids.contains(&expected),
                "ins tab is missing control {expected}"
            );
        }
        // The new controls reuse commands other tabs already own (sweep-register safe).
        assert_eq!(ins_command("insert-comment"), Some("addComment"));
        assert_eq!(ins_command("insert-header-footer"), Some("editHeader"));
        assert_eq!(ins_command("insert-page-number"), Some("insertPageNumber"));
    }

    #[test]
    fn insert_tab_shape_label_survives_the_capture_filter() {
        // wo-local-capture.cjs drops any label matching ^(Back|Save|Download As|Print|
        // Protect|Info|Help|S)/i — a bare "Shape" would never reach the parity scorer.
        // The bilingual "Form (Shape)" normalises to OO's golden key (Form -> shape).
        let label = ins_label("insert-shape").expect("ins tab has insert-shape");
        assert_eq!(label, "Form (Shape)");
        assert!(
            !label.starts_with(['S', 's']),
            "ins labels must not start with S: the capture filter eats them ({label})"
        );
    }

    #[test]
    fn insert_tab_control_ids_are_unique_across_groups() {
        // Every group of the active tab mounts at once, so unlike the generated per-group
        // uniqueness check, control ids must not repeat across the whole ins tab.
        let mut ids = ins_controls();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "duplicate control id across ins groups");
    }
}
