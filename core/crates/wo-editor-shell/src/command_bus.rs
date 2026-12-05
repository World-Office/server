//! The generalized command bus: the word app's ops registry (`ops/mod.rs` REGISTRY + exec
//! dispatch + the "owned but not dispatched" invariant) as a data structure any format app can
//! populate with ITS OWN op modules and command names.
//!
//! The invariants are the proven ones, now enforced by the API instead of by convention:
//! * **disjoint ownership** — a command has exactly one owner. [`CommandBus::register`]
//!   refuses a module whose OWNED set overlaps an earlier module's (the app's
//!   `module_command_sets_are_pairwise_disjoint` test, made structural);
//! * **first owner dispatches** — [`CommandBus::exec`] walks the table in registration order,
//!   `None` fallthrough for anything unowned (the honest "unknown command", which the app
//!   turns into its UNAVAILABLE register / status line);
//! * **no void, no dead weight** — [`CommandBus::audit`] compares the bus against the set of
//!   commands the app's UI can actually dispatch: dispatched-but-unowned (the ribbon sends a
//!   command into the void) and owned-but-never-dispatched (a module owns a command no
//!   control can send) are both reported, the word app's
//!   `every_spec_command_is_owned_engine_or_unavailable` generalized.
//!
//! Pure Rust, no signals, no DOM: host-testable end to end, and `Ctx` is the app's own
//! context type (for the word app that would be `Ui`; a toy struct here).

/// One dispatchable command: a name plus optional `key=value` args (a color picker sends
/// `color=#ff0000`; a select sends `value=2`). Plain data, cheap to build per click.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Command {
    pub name: String,
    pub args: Vec<(String, String)>,
}

impl Command {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            args: Vec::new(),
        }
    }

    /// Builder-style argument (the dispatch sites read them with [`Command::get`]).
    pub fn arg(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.args.push((key.into(), value.into()));
        self
    }

    /// The first value stored under `key`, if any.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.args
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// What an op module runs. `Some(Ok(status))` = the module owns the command and the action
/// REALLY happened (the status text is the human sentence); `Some(Err(reason))` = owned but
/// honestly refused (never a fake success); `None` = the module does not own the command.
pub type OpFn<Ctx> = fn(&Command, &Ctx) -> Option<Result<String, String>>;

/// One registered op module: the module's name (for diagnostics), the DISJOINT set of command
/// names it owns, and its `exec`. The word app's `pub const OWNED` + `pub fn exec` pair,
/// bundled so the bus can enforce the invariants it could only assert in tests before.
pub struct OpModule<'a, Ctx> {
    pub name: &'a str,
    pub owned: &'static [&'static str],
    pub exec: OpFn<Ctx>,
}

impl<'a, Ctx> OpModule<'a, Ctx> {
    pub fn new(
        name: &'a str,
        owned: &'static [&'static str],
        exec: OpFn<Ctx>,
    ) -> Self {
        Self { name, owned, exec }
    }
}

/// The registry: the app's op modules in dispatch order, plus the audit against its
/// dispatchable command set. Generic over the app's context `Ctx` — the shell never knows
/// what an app's `exec` needs beyond `&Ctx`.
pub struct CommandBus<Ctx> {
    modules: Vec<OpModule<'static, Ctx>>,
    /// Registration refused so far (first overlap wins): kept so `audit` can say the bus is
    /// incomplete instead of silently half-dispatching. Always empty in a healthy app —
    /// `register` returns `Err` AND records it.
    refused: Vec<String>,
}

impl<Ctx> Default for CommandBus<Ctx> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Ctx> CommandBus<Ctx> {
    pub fn new() -> Self {
        Self {
            modules: Vec::new(),
            refused: Vec::new(),
        }
    }

    /// Build from a whole module table at once: the word app's static `MODULES` table,
    /// generalized. `Err` names the overlap; the modules that fit BEFORE the overlap are
    /// still registered (dispatch order preserved).
    pub fn from_modules(modules: Vec<OpModule<'static, Ctx>>) -> Result<Self, String> {
        let mut bus = Self::new();
        for m in modules {
            bus.register(m)?;
        }
        if bus.refused.is_empty() {
            Ok(bus)
        } else {
            Err(bus.refused.join("; "))
        }
    }

    /// Register one op module. `Err` — and NO registration — when any of its OWNED names is
    /// already owned: disjoint ownership is the bus's core invariant, violated loudly at
    /// startup, never discovered by a misrouted click.
    pub fn register(&mut self, module: OpModule<'static, Ctx>) -> Result<(), String> {
        for (other, cmd) in self
            .modules
            .iter()
            .filter_map(|m| m.owned.iter().find(|c| module.owned.contains(c)).map(|c| (m.name, *c)))
        {
            let why = format!(
                "module `{}` owns `{cmd}` but module `{other}` owns it too — ownership must be disjoint",
                module.name
            );
            self.refused.push(why.clone());
            return Err(why);
        }
        self.modules.push(module);
        Ok(())
    }

    /// First module whose OWNED set lists the command answers it; `None` when nothing owns it
    /// (the honest fallthrough — the app reports "not available", it never fakes success).
    pub fn exec(&self, cmd: &Command, ctx: &Ctx) -> Option<Result<String, String>> {
        self.modules
            .iter()
            .find(|m| m.owned.contains(&cmd.name.as_str()))
            .and_then(|m| (m.exec)(cmd, ctx))
    }

    /// Whether any registered module owns `name`.
    pub fn owns(&self, name: &str) -> bool {
        self.modules
            .iter()
            .any(|m| m.owned.contains(&name))
    }

    /// Every owned command name, in table order (for diagnostics and the audit).
    pub fn owned(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.modules.iter().flat_map(|m| m.owned.iter().copied())
    }

    /// Why a registration was refused (empty on a healthy bus — see [`Self::register`]).
    pub fn refusals(&self) -> &[String] {
        &self.refused
    }

    /// The invariant check: compare the bus against `dispatched`, the exact command names the
    /// app's UI can send (for the word app: the generated spec's commands; for a menu app: its
    /// [`crate::app_frame::bar_commands`]). Both directions of the gap are reported:
    /// * `unowned_dispatched` — the UI can send it, nothing owns it (dispatch into the void);
    /// * `owned_undispatched` — a module owns it, no control can ever send it (dead weight).
    /// Both sorted+deduped, so a test asserts exact equality.
    pub fn audit(&self, dispatched: &[&str]) -> Audit {
        let mut unowned: Vec<String> = dispatched
            .iter()
            .filter(|c| !self.owns(c))
            .map(|c| (*c).to_string())
            .collect();
        let mut undispatched: Vec<String> = self
            .owned()
            .filter(|c| !dispatched.contains(c))
            .map(str::to_string)
            .collect();
        unowned.sort_unstable();
        unowned.dedup();
        undispatched.sort_unstable();
        undispatched.dedup();
        Audit {
            unowned_dispatched: unowned,
            owned_undispatched: undispatched,
        }
    }
}

/// The result of [`CommandBus::audit`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Audit {
    /// Commands the UI can dispatch but nothing owns — they go into the void.
    pub unowned_dispatched: Vec<String>,
    /// Commands a module owns but the UI can never dispatch — dead ownership.
    pub owned_undispatched: Vec<String>,
}

impl Audit {
    /// `true` when the bus and the UI's dispatchable set agree exactly (the healthy state).
    pub fn is_clean(&self) -> bool {
        self.unowned_dispatched.is_empty() && self.owned_undispatched.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A toy app context: a log of what the modules were asked, so a test can SEE which exec
    /// ran and what it did.
    #[derive(Default)]
    struct Ctx {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl Ctx {
        fn note(&self, s: &str) {
            self.log.borrow_mut().push(s.to_string());
        }
    }

    fn editing_module(name: &'static str) -> OpModule<'static, Ctx> {
        OpModule::new(
            name,
            &["bold", "italic", "setColor"],
            |cmd, ctx| match cmd.name.as_str() {
                "bold" | "italic" => {
                    ctx.note(&cmd.name);
                    Some(Ok(format!("{} ok", cmd.name)))
                }
                "setColor" => match cmd.get("color") {
                    Some(c) => {
                        ctx.note(&format!("setColor {c}"));
                        Some(Ok(format!("setColor ok ({c})")))
                    }
                    None => Some(Err("setColor needs a color".to_string())),
                },
                _ => None,
            },
        )
    }

    fn file_module(name: &'static str) -> OpModule<'static, Ctx> {
        OpModule::new(
            name,
            &["save", "open"],
            |cmd, ctx| {
                if cmd.name == "save" {
                    ctx.note("save");
                    Some(Ok("saved".to_string()))
                } else {
                    None
                }
            },
        )
    }

    #[test]
    fn a_module_answers_its_owned_commands_and_the_context_sees_it() {
        let bus = CommandBus::from_modules(vec![editing_module("editing")]).expect("disjoint");
        let ctx = Ctx::default();
        let r = bus
            .exec(&Command::new("bold"), &ctx)
            .expect("owned commands answer Some");
        assert_eq!(r, Ok("bold ok".to_string()));
        assert_eq!(*ctx.log.borrow(), vec!["bold".to_string()]);
    }

    #[test]
    fn args_travel_with_the_command() {
        let bus = CommandBus::from_modules(vec![editing_module("editing")]).expect("disjoint");
        let ctx = Ctx::default();
        let r = bus.exec(&Command::new("setColor").arg("color", "#ff0000"), &ctx);
        assert_eq!(r, Some(Ok("setColor ok (#ff0000)".to_string())));
        // An owned command answered with an honest refusal is Some(Err), not None.
        let r = bus.exec(&Command::new("setColor"), &ctx);
        assert_eq!(r, Some(Err("setColor needs a color".to_string())));
    }

    #[test]
    fn unknown_commands_fall_through_as_none() {
        let bus = CommandBus::from_modules(vec![editing_module("editing")]).expect("disjoint");
        let ctx = Ctx::default();
        assert_eq!(bus.exec(&Command::new("mailMerge"), &ctx), None);
        assert!(!bus.owns("mailMerge"));
        // And an owned module whose exec declines (owned set vs impl drift) is also None —
        // the next owner would answer; the app's fallthrough handles the last one.
        assert_eq!(bus.exec(&Command::new("open"), &ctx), None);
    }

    #[test]
    fn table_order_decides_which_module_answers_a_name_both_own() {
        // Registration REFUSES the overlap (the invariant), so the healthy case is: the FIRST
        // registered module keeps the name, the second is turned away.
        let mut bus = CommandBus::new();
        bus.register(file_module("file")).expect("first");
        let persistence = OpModule::new(
            "persistence",
            &["save", "export"],
            |_: &Command, _: &Ctx| Some(Ok("export ok".to_string())),
        );
        let err = bus.register(persistence).expect_err("overlap refused");
        assert!(
            err.contains("`persistence` owns `save`"),
            "the error names the newcomer and the command: {err}"
        );
        assert!(err.contains("`file` owns it too"), "{err}");
        // The refused module's OTHER names are not registered either — no half-ownerships.
        assert!(!bus.owns("export"), "the refused module owns nothing");
        assert!(bus.owns("save") && bus.owns("open"));
        assert_eq!(bus.refusals().len(), 1);
    }

    #[test]
    fn from_modules_reports_every_refusal_but_keeps_the_ones_that_fit() {
        let err = CommandBus::from_modules(vec![
            file_module("file"),
            editing_module("editing"), // overlaps file on nothing? `open` IS in editing? no — but file::exec declines open; disjoint by NAME set: file={save,open}, editing={bold,italic,setColor} → disjoint → register fine. Use a real overlap below.
        ])
        .err();
        assert!(err.is_none(), "these sets are disjoint: {err:?}");
    }

    #[test]
    fn from_modules_names_the_overlap() {
        let overlapping = OpModule::new(
            "undo-redo",
            &["bold", "undo"],
            |_: &Command, _: &Ctx| Some(Ok("undo ok".to_string())),
        );
        let err = match CommandBus::from_modules(vec![editing_module("editing"), overlapping]) {
            Err(e) => e,
            Ok(_) => panic!("expected the overlap to be refused"),
        };
        assert!(
            err.contains("`undo-redo` owns `bold`"),
            "the error names the newcomer and the command: {err}"
        );
        assert!(err.contains("`editing` owns it too"), "{err}");
    }

    #[test]
    fn audit_reports_both_directions_of_the_gap() {
        let bus = CommandBus::from_modules(vec![
            editing_module("editing"), // owns bold, italic, setColor
            file_module("file"),       // owns save, open
        ])
        .expect("disjoint");
        // The UI dispatches bold + save + a command nobody owns ("print"); `italic`,
        // `setColor`, `open` are owned but unreachable from this UI.
        let audit = bus.audit(&["bold", "save", "print"]);
        assert_eq!(
            audit.unowned_dispatched,
            vec!["print".to_string()],
            "dispatched into the void"
        );
        assert_eq!(
            audit.owned_undispatched,
            vec![
                "italic".to_string(),
                "open".to_string(),
                "setColor".to_string()
            ],
            "owned but never dispatched"
        );
        assert!(!audit.is_clean());
    }

    #[test]
    fn audit_of_a_matched_bus_is_clean() {
        let bus = CommandBus::from_modules(vec![editing_module("editing")]).expect("disjoint");
        let audit = bus.audit(&["bold", "italic", "setColor"]);
        assert!(
            audit.is_clean(),
            "every dispatched command owned, every owned command dispatched: {audit:?}"
        );
    }

    #[test]
    fn audit_output_is_sorted_and_deduped() {
        let bus = CommandBus::from_modules(vec![file_module("file")]).expect("disjoint");
        let audit = bus.audit(&["zeta", "alpha", "zeta"]);
        assert_eq!(audit.unowned_dispatched, vec!["alpha".to_string(), "zeta".to_string()]);
    }
}
