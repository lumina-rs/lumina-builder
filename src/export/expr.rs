//! A builder-call expression tree, and a printer whose output is already
//! `rustfmt`-formatted.
//!
//! A widget tree lowers to nested builder chains, so the emitter cannot decide
//! where to break lines by looking at one call at a time: whether
//! `vstack(vec![..]).gap(..).build()` fits depends on how deep it sits and on
//! how its children rendered. Building the expression first and printing it
//! last puts that decision in one place.
//!
//! The printer reproduces the `rustfmt` defaults the generated files are
//! checked against (`super`'s `generated_code_is_rustfmt_clean`):
//!
//! - a call, array, or chain stays on one line while it fits its width budget;
//! - a call or array whose last argument is block-like (a closure body, a
//!   `vec![..]`, a `{ .. }` capture block) keeps its opening line and lets that
//!   argument overflow, rather than indenting every argument;
//! - a chain that cannot stay flat puts each `.method()` on its own line,
//!   indented one step — or at the chain's own indent when the receiver itself
//!   broke across lines.

/// `max_width`: the longest line `rustfmt` will leave alone.
const MAX_WIDTH: usize = 100;

/// `chain_width`: the longest method chain that may stay on one line.
const CHAIN_WIDTH: usize = 60;

/// `fn_call_width` and `array_width`, which share a value: the longest call or
/// array literal that may stay on one line.
const CALL_WIDTH: usize = 60;

/// One indentation step.
const STEP: usize = 4;

/// A statement inside [`Expr::StmtsBlock`] (§1.10 responsive codegen).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum BlockStmt {
    /// Pre-formatted statement text (may span lines).
    Raw(String),
    /// `let <name> = <value>;`.
    Let { name: String, value: Expr },
    /// `<expr>;`.
    Expr(Expr),
    /// `if <cond> { <body...> }`.
    If { cond: String, body: Vec<BlockStmt> },
}

/// A Rust expression in the shapes the widget emitter produces.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    /// Source that is already a single token sequence: a literal, a path, a
    /// field access. Never broken across lines.
    Atom(String),
    /// `name(a, b)`.
    Call { name: String, args: Vec<Expr> },
    /// `vec![a, b]`.
    Vector(Vec<Expr>),
    /// `&[a, b]` — the borrowed slice the option-list widgets take.
    Slice(Vec<Expr>),
    /// `head.first(..).second(..)`.
    Chain { head: Box<Expr>, links: Vec<Link> },
    /// `{ stmt; stmt; tail }` — the capture block an event closure needs.
    /// Always printed across lines, which is what makes it block-like.
    Block { stmts: Vec<String>, tail: Box<Expr> },
    /// `{ stmt; ... tail }` with structured statements (lets, ifs, pushes).
    StmtsBlock {
        stmts: Vec<BlockStmt>,
        tail: Box<Expr>,
    },
    /// `if cond { then_branch } else { else_branch }`.
    IfElse {
        cond: String,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },
    /// `move |args| body`.
    Closure { params: String, body: Box<Expr> },
    /// `match scrutinee { Pattern => body, ... }` — emitted for stateful nodes (§1.16).
    Match {
        scrutinee: String,
        arms: Vec<(String, Expr)>,
    },
}

/// One `.name(args)` method call or `.name` field access step of a [`Expr::Chain`].
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Link {
    pub(super) name: String,
    pub(super) args: Vec<Expr>,
    pub(super) is_field: bool,
}

impl Expr {
    /// An identifier, literal, or path, used verbatim.
    pub(super) fn atom(text: impl Into<String>) -> Self {
        Expr::Atom(text.into())
    }

    /// A call with no arguments.
    pub(super) fn call0(name: impl Into<String>) -> Self {
        Expr::Call {
            name: name.into(),
            args: Vec::new(),
        }
    }

    /// A call with arguments.
    pub(super) fn call(name: impl Into<String>, args: Vec<Expr>) -> Self {
        Expr::Call {
            name: name.into(),
            args,
        }
    }

    /// Appends `.name(args)`, starting a chain if this is not one already.
    pub(super) fn method(self, name: impl Into<String>, args: Vec<Expr>) -> Self {
        let link = Link {
            name: name.into(),
            args,
            is_field: false,
        };
        match self {
            Expr::Chain { head, mut links } => {
                links.push(link);
                Expr::Chain { head, links }
            }
            head => Expr::Chain {
                head: Box::new(head),
                links: vec![link],
            },
        }
    }

    /// Appends a `.field` access, starting a chain if this is not one already.
    pub(super) fn field(self, name: impl Into<String>) -> Self {
        let link = Link {
            name: name.into(),
            args: Vec::new(),
            is_field: true,
        };
        match self {
            Expr::Chain { head, mut links } => {
                links.push(link);
                Expr::Chain { head, links }
            }
            head => Expr::Chain {
                head: Box::new(head),
                links: vec![link],
            },
        }
    }

    /// Builds a field-access chain from a dot-separated path (e.g. `"state.tasks"`
    /// → `state.tasks`) so `rustfmt`-style chain breaking splits field steps when
    /// chained with `.iter().map(...)`.
    pub(super) fn path_chain(path: &str) -> Self {
        let mut parts = path.split('.');
        let Some(first) = parts.next() else {
            return Expr::atom(path);
        };
        let mut expr = Expr::atom(first);
        for seg in parts {
            expr = expr.field(seg);
        }
        expr
    }

    /// Appends `.name()`.
    pub(super) fn method0(self, name: impl Into<String>) -> Self {
        self.method(name, Vec::new())
    }

    /// The expression on one line, or `None` if it contains a construct that
    /// `rustfmt` always breaks (a capture block).
    fn flat(&self) -> Option<String> {
        match self {
            Expr::Atom(text) => Some(text.clone()),
            Expr::Call { name, args } => Some(format!("{name}({})", flat_list(args)?)),
            Expr::Vector(items) => Some(format!("vec![{}]", flat_list(items)?)),
            Expr::Slice(items) => Some(format!("&[{}]", flat_list(items)?)),
            Expr::Chain { head, links } => {
                let mut out = head.flat()?;
                for link in links {
                    out.push_str(&link.flat()?);
                }
                Some(out)
            }
            Expr::Block { .. }
            | Expr::StmtsBlock { .. }
            | Expr::IfElse { .. }
            | Expr::Match { .. } => None,
            Expr::Closure { params, body } => Some(format!("{params} {}", body.flat()?)),
        }
    }

    /// Whether this expression can be the overflowing last argument of an
    /// enclosing call — that is, whether it ends in a delimiter `rustfmt` is
    /// willing to leave hanging off the opening line.
    fn overflows(&self) -> bool {
        match self {
            Expr::Block { .. }
            | Expr::StmtsBlock { .. }
            | Expr::IfElse { .. }
            | Expr::Match { .. }
            | Expr::Vector(_)
            | Expr::Slice(_) => true,
            // A closure body can always be wrapped in braces, so a closure can
            // always hang off the line that opens it.
            Expr::Closure { .. } => true,
            Expr::Call { args, .. } => args.last().is_some_and(Expr::overflows),
            Expr::Chain { head, links } => {
                head.flat().is_some()
                    && links
                        .last()
                        .is_some_and(|l| l.args.last().is_some_and(Expr::overflows))
            }
            Expr::Atom(_) => false,
        }
    }

    /// Renders the expression at `indent`. The first line carries no
    /// indentation — the caller has already placed it — and every later line
    /// is indented in full.
    pub(super) fn render(&self, indent: usize) -> String {
        match self {
            Expr::Atom(text) => text.clone(),
            Expr::Call { name, args } => render_args(name, "(", ")", args, indent),
            Expr::Vector(items) => render_args("vec!", "[", "]", items, indent),
            Expr::Slice(items) => render_args("&", "[", "]", items, indent),
            Expr::Chain { head, links } => render_chain(head, links, indent),
            Expr::Block { stmts, tail } => {
                let body = pad(indent + STEP);
                let mut out = String::from("{\n");
                for stmt in stmts {
                    for line in stmt.lines() {
                        out.push_str(&body);
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                out.push_str(&body);
                out.push_str(&tail.render(indent + STEP));
                out.push('\n');
                out.push_str(&pad(indent));
                out.push('}');
                out
            }
            Expr::StmtsBlock { stmts, tail } => {
                let body_indent = indent + STEP;
                let mut out = String::from("{\n");
                for stmt in stmts {
                    render_block_stmt(stmt, body_indent, &mut out);
                }
                out.push_str(&pad(body_indent));
                out.push_str(&tail.render(body_indent));
                out.push('\n');
                out.push_str(&pad(indent));
                out.push('}');
                out
            }
            Expr::IfElse {
                cond,
                then_branch,
                else_branch,
            } => {
                let body_indent = indent + STEP;
                let body_pad = pad(body_indent);
                let p = pad(indent);
                format!(
                    "if {cond} {{\n{body_pad}{}\n{p}}} else {{\n{body_pad}{}\n{p}}}",
                    then_branch.render(body_indent),
                    else_branch.render(body_indent),
                )
            }
            Expr::Closure { body, .. } if matches!(**body, Expr::Block { .. }) => {
                self.render_overflowed(indent)
            }
            Expr::Closure { params, body } => {
                let rendered_body = body.render(indent);
                if !rendered_body.contains('\n')
                    && indent + params.len() + 1 + rendered_body.len() <= MAX_WIDTH
                {
                    format!("{params} {rendered_body}")
                } else {
                    self.render_overflowed(indent)
                }
            }
            Expr::Match { scrutinee, arms } => {
                let arm_indent = indent + STEP;
                let arm_pad = pad(arm_indent);
                let mut out = format!("match {scrutinee} {{\n");
                for (pat, body) in arms {
                    if matches!(
                        body,
                        Expr::Block { .. }
                            | Expr::StmtsBlock { .. }
                            | Expr::IfElse { .. }
                            | Expr::Match { .. }
                    ) {
                        out.push_str(&arm_pad);
                        out.push_str(pat);
                        out.push_str(" => ");
                        out.push_str(&body.render(arm_indent));
                        out.push('\n');
                    } else {
                        let rendered_inline = body.render(arm_indent);
                        let is_multiline = rendered_inline.contains('\n');
                        let first_line_len = rendered_inline.lines().next().map_or(0, str::len);
                        let trailing = usize::from(!is_multiline);
                        if arm_indent + pat.len() + 4 + first_line_len + trailing <= MAX_WIDTH {
                            out.push_str(&arm_pad);
                            out.push_str(pat);
                            out.push_str(" => ");
                            out.push_str(&rendered_inline);
                            out.push_str(",\n");
                        } else {
                            out.push_str(&arm_pad);
                            out.push_str(pat);
                            out.push_str(" => {\n");
                            out.push_str(&pad(arm_indent + STEP));
                            out.push_str(&body.render(arm_indent + STEP));
                            out.push('\n');
                            out.push_str(&arm_pad);
                            out.push_str("}\n");
                        }
                    }
                }
                out.push_str(&pad(indent));
                out.push('}');
                out
            }
        }
    }

    /// The expression as the argument hanging off the line that opens it. The
    /// flat form is not on offer there: it was already rejected as too wide by
    /// the caller, so a closure takes braces and a `vec![..]` breaks open.
    fn render_overflowed(&self, indent: usize) -> String {
        match self {
            // A body that is already a block brings its own braces.
            Expr::Closure { params, body } if matches!(**body, Expr::Block { .. }) => {
                format!("{params} {}", body.render(indent))
            }
            Expr::Closure { params, body } => format!(
                "{params} {{\n{}{}\n{}}}",
                pad(indent + STEP),
                body.render(indent + STEP),
                pad(indent)
            ),
            Expr::Vector(items) => broken_args("vec!", "[", "]", items, indent),
            Expr::Slice(items) => broken_args("&", "[", "]", items, indent),
            other => other.render(indent),
        }
    }
}

fn render_block_stmt(stmt: &BlockStmt, indent: usize, out: &mut String) {
    let p = pad(indent);
    match stmt {
        BlockStmt::Raw(text) => {
            for line in text.lines() {
                out.push_str(&p);
                out.push_str(line);
                out.push('\n');
            }
        }
        BlockStmt::Let { name, value } => {
            let prefix = format!("let {name} = ");
            if let Some(flat) = value.flat()
                && indent + prefix.len() + flat.len() < MAX_WIDTH
            {
                out.push_str(&p);
                out.push_str(&prefix);
                out.push_str(&flat);
                out.push_str(";\n");
            } else {
                out.push_str(&p);
                out.push_str(&prefix);
                out.push_str(&value.render_overflowed(indent));
                out.push_str(";\n");
            }
        }
        BlockStmt::Expr(expr) => {
            out.push_str(&p);
            out.push_str(&expr.render(indent));
            out.push_str(";\n");
        }
        BlockStmt::If { cond, body } => {
            out.push_str(&p);
            out.push_str("if ");
            out.push_str(cond);
            out.push_str(" {\n");
            for inner in body {
                render_block_stmt(inner, indent + STEP, out);
            }
            out.push_str(&p);
            out.push_str("}\n");
        }
    }
}

impl Link {
    /// The link on one line, `None` if its arguments cannot be.
    fn flat(&self) -> Option<String> {
        if self.is_field {
            Some(format!(".{}", self.name))
        } else {
            Some(format!(".{}({})", self.name, flat_list(&self.args)?))
        }
    }

    /// The link rendered on its own line at `indent`.
    fn render(&self, indent: usize) -> String {
        if self.is_field {
            format!(".{}", self.name)
        } else {
            render_args(&format!(".{}", self.name), "(", ")", &self.args, indent)
        }
    }
}

/// The comma-separated argument list on one line, or `None` if any argument
/// must break.
fn flat_list(args: &[Expr]) -> Option<String> {
    let parts: Option<Vec<String>> = args.iter().map(Expr::flat).collect();
    Some(parts?.join(", "))
}

/// Renders `name<open>args<close>` — a call or an array literal, which
/// `rustfmt` breaks by the same rules. The width budget is the *arguments*,
/// not the whole call: `fn_call_width` and `array_width` both measure what is
/// between the delimiters.
fn render_args(name: &str, open: &str, close: &str, args: &[Expr], indent: usize) -> String {
    if let Some(list) = flat_list(args) {
        let flat = format!("{name}{open}{list}{close}");
        if list.len() <= CALL_WIDTH && indent + flat.len() <= MAX_WIDTH {
            return flat;
        }
    }

    broken_args(name, open, close, args, indent)
}

/// Renders a call or array that is known not to fit on one line: the last
/// argument hangs if it can, otherwise every argument takes a line.
fn broken_args(name: &str, open: &str, close: &str, args: &[Expr], indent: usize) -> String {
    if let Some(overflowed) = overflow_last(name, open, close, args, indent) {
        return overflowed;
    }

    let item = pad(indent + STEP);
    let mut out = format!("{name}{open}\n");
    for arg in args {
        out.push_str(&item);
        out.push_str(&arg.render(indent + STEP));
        out.push_str(",\n");
    }
    out.push_str(&pad(indent));
    out.push_str(close);
    out
}

/// Renders `name<open>..., last<close>` with `last` hanging off the opening
/// line, when the last argument is block-like and the opening line fits.
///
/// A `vec![..]` or slice only hangs when it is the *only* argument; alongside
/// others it would bury itself, so `rustfmt` indents every argument instead.
/// Trailing closures and `{ .. }` blocks hang whenever the opening line fits.
fn overflow_last(
    name: &str,
    open: &str,
    close: &str,
    args: &[Expr],
    indent: usize,
) -> Option<String> {
    let (last, rest) = args.split_last()?;
    if !last.overflows() {
        return None;
    }
    if !rest.is_empty()
        && !matches!(
            last,
            Expr::Closure { .. } | Expr::Block { .. } | Expr::StmtsBlock { .. }
        )
    {
        return None;
    }
    let mut prefix = format!("{name}{open}");
    if !rest.is_empty() {
        let rest_flat = flat_list(rest)?;
        if rest_flat.len() > CALL_WIDTH {
            return None;
        }
        prefix.push_str(&rest_flat);
        prefix.push_str(", ");
    }
    let body = last.render_overflowed(indent);
    let budget = if body.contains('\n') {
        MAX_WIDTH
    } else {
        CALL_WIDTH
    };
    (hangs(&body) && fits_opening(indent, &prefix, &body, budget))
        .then(|| format!("{prefix}{body}{close}"))
}

/// Whether a rendering can hang off the line that opens it: either it is one
/// line, or its first line ends at an opening delimiter with the rest inside.
/// A receiver whose own chain broke does not qualify — `rustfmt` gives it a
/// line of its own instead.
fn hangs(body: &str) -> bool {
    match body.split_once('\n') {
        None => true,
        Some((first, _)) => first.ends_with(['{', '[', '(']),
    }
}

/// Renders a method chain.
///
/// `chain_width` binds a chain of two or more calls; a receiver with a single
/// `.method()` on it is not a chain to `rustfmt` and only has to fit the line.
/// Either way the receiver must first fit on one line by its own rules — a
/// call whose arguments broke takes the whole chain with it.
fn render_chain(head: &Expr, links: &[Link], indent: usize) -> String {
    let rendered_head = head.render(indent);
    if !rendered_head.contains('\n')
        && let Some(flat) = (Expr::Chain {
            head: Box::new(head.clone()),
            links: links.to_vec(),
        })
        .flat()
        && (links.len() <= 1 || flat.len() <= CHAIN_WIDTH)
        && indent + flat.len() <= MAX_WIDTH
    {
        return flat;
    }

    if let Some(overflowed) = overflow_chain(head, links, indent) {
        return overflowed;
    }

    // A receiver that broke across lines ends at this indent, so the links
    // align with it instead of stepping in from a line that is no longer there.
    let link_indent = if rendered_head.contains('\n') {
        indent
    } else {
        indent + STEP
    };
    // A receiver no wider than one indent step - the `s` of a style closure -
    // is left carrying its first link, rather than stranded on a line of its own.
    let mut links = links;
    let mut out = rendered_head;
    if out.len() <= STEP
        && !out.contains('\n')
        && let Some((first, tail)) = links.split_first()
    {
        out.push_str(&first.render(indent));
        links = tail;
    }
    for link in links {
        out.push('\n');
        out.push_str(&pad(link_indent));
        out.push_str(&link.render(link_indent));
    }
    out
}

/// Renders a chain flat up to its final `.method(`, letting that method's
/// block-like argument hang off the line — or, when the final call's arguments
/// break vertically and the prefix stays within `CHAIN_WIDTH`, keeping the
/// short prefix chain on the opening line as `rustfmt` does.
fn overflow_chain(head: &Expr, links: &[Link], indent: usize) -> Option<String> {
    let (last, rest) = links.split_last()?;
    let (arg, earlier) = last.args.split_last()?;
    // Breaking the chain is the better fix when the offending link would fit
    // on a line of its own; only a link that still overflows there hangs.
    if last
        .flat()
        .is_some_and(|f| f.len() <= CALL_WIDTH && indent + STEP + f.len() <= MAX_WIDTH)
    {
        return None;
    }

    let mut base = head.flat()?;
    for link in rest {
        base.push_str(&link.flat()?);
    }
    let call_prefix = format!("{base}.{}(", last.name);
    if arg.overflows() {
        let mut prefix = call_prefix.clone();
        if !earlier.is_empty() {
            prefix.push_str(&flat_list(earlier)?);
            prefix.push_str(", ");
        }
        let body = arg.render_overflowed(indent);
        if hangs(&body) && fits_opening(indent, &prefix, &body, CHAIN_WIDTH) {
            return Some(format!("{prefix}{body})"));
        }
    }
    if !arg.overflows()
        && call_prefix.len() <= CHAIN_WIDTH
        && indent + call_prefix.len() <= MAX_WIDTH
    {
        let rendered = render_args(
            &format!("{base}.{}", last.name),
            "(",
            ")",
            &last.args,
            indent,
        );
        if rendered.starts_with(&format!("{call_prefix}\n")) {
            return Some(rendered);
        }
    }
    None
}

/// Whether `prefix` followed by the first line of `body` may open a hanging
/// argument: the opening line has to fit both the line limit and `budget`, the
/// construct's own width allowance.
fn fits_opening(indent: usize, prefix: &str, body: &str, budget: usize) -> bool {
    let first = body.split('\n').next().unwrap_or(body);
    let opening = prefix.len() + first.len();
    opening <= budget && indent + opening <= MAX_WIDTH
}

/// `n` spaces.
fn pad(n: usize) -> String {
    " ".repeat(n)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// The capture block an event handler lowers to.
    fn capture(stmt: &str, tail: &str) -> Expr {
        Expr::Block {
            stmts: vec![stmt.to_string()],
            tail: Box::new(Expr::atom(tail)),
        }
    }

    fn label(text: &str) -> Expr {
        Expr::call("label", vec![Expr::atom(format!("\"{text}\""))]).method0("build")
    }

    #[test]
    fn a_short_chain_stays_on_one_line() {
        let expr = Expr::call("vstack", vec![Expr::Vector(vec![label("Home")])])
            .method("gap", vec![Expr::atom("Space::Lg")])
            .method0("build");
        assert_eq!(
            expr.render(4),
            "vstack(vec![label(\"Home\").build()]).gap(Space::Lg).build()"
        );
    }

    #[test]
    fn a_chain_past_its_budget_breaks_one_method_per_line() {
        let expr = Expr::call(
            "vstack",
            vec![Expr::Vector(vec![label("Home"), label("Second")])],
        )
        .method("gap", vec![Expr::atom("Space::Lg")])
        .method0("build");
        assert_eq!(
            expr.render(4),
            "vstack(vec![label(\"Home\").build(), label(\"Second\").build()])\n\
             \x20       .gap(Space::Lg)\n\
             \x20       .build()"
        );
    }

    #[test]
    fn links_align_with_a_receiver_that_broke() {
        let expr = Expr::call(
            "vstack",
            vec![Expr::Vector(vec![
                label("Home"),
                label("Second one here now"),
            ])],
        )
        .method("gap", vec![Expr::atom("Space::Lg")])
        .method0("build");
        assert_eq!(
            expr.render(4),
            "vstack(vec![\n\
             \x20       label(\"Home\").build(),\n\
             \x20       label(\"Second one here now\").build(),\n\
             \x20   ])\n\
             \x20   .gap(Space::Lg)\n\
             \x20   .build()"
        );
    }

    #[test]
    fn a_trailing_capture_block_hangs_off_a_short_chain() {
        let expr = Expr::call("button", vec![Expr::atom("\"Save\"")])
            .method0("build")
            .method(
                "on_click",
                vec![capture(
                    "let nav = state.nav.clone();",
                    "move || nav.push(Screen::Settings)",
                )],
            );
        assert_eq!(
            expr.render(4),
            "button(\"Save\").build().on_click({\n\
             \x20       let nav = state.nav.clone();\n\
             \x20       move || nav.push(Screen::Settings)\n\
             \x20   })"
        );
    }

    #[test]
    fn a_long_chain_breaks_even_when_it_ends_in_a_block() {
        let expr = Expr::call("button", vec![Expr::atom("\"A very long button label\"")])
            .method("variant", vec![Expr::atom("ButtonVariant::Primary")])
            .method0("build")
            .method(
                "on_click",
                vec![capture(
                    "let nav = state.nav.clone();",
                    "move || nav.push(Screen::Settings)",
                )],
            );
        assert_eq!(
            expr.render(4),
            "button(\"A very long button label\")\n\
             \x20       .variant(ButtonVariant::Primary)\n\
             \x20       .build()\n\
             \x20       .on_click({\n\
             \x20           let nav = state.nav.clone();\n\
             \x20           move || nav.push(Screen::Settings)\n\
             \x20       })"
        );
    }

    #[test]
    fn a_closure_that_fits_needs_no_braces() {
        let expr = Expr::call("slider", vec![Expr::atom("&state.ui.vol")])
            .method(
                "on_change",
                vec![Expr::Closure {
                    params: "move |_|".to_string(),
                    body: Box::new(Expr::atom("f(&state)")),
                }],
            )
            .method0("build");
        assert_eq!(
            expr.render(4),
            "slider(&state.ui.vol).on_change(move |_| f(&state)).build()"
        );
    }

    #[test]
    fn a_link_that_fits_its_own_line_breaks_rather_than_hangs() {
        let expr = Expr::call("label", vec![Expr::atom("\"x\"")])
            .method0("build")
            .method(
                "with_style",
                vec![Expr::Closure {
                    params: "|s|".to_string(),
                    body: Box::new(
                        Expr::atom("s")
                            .method("opacity", vec![Expr::atom("0.5")])
                            .method("corner_radius", vec![Expr::atom("4.0")]),
                    ),
                }],
            );
        assert_eq!(
            expr.render(4),
            "label(\"x\")\n\
             \x20       .build()\n\
             \x20       .with_style(|s| s.opacity(0.5).corner_radius(4.0))"
        );
    }

    #[test]
    fn a_link_too_wide_for_its_own_line_hangs_its_closure_in_braces() {
        let expr = Expr::call("label", vec![Expr::atom("\"x\"")])
            .method0("build")
            .method(
                "with_style",
                vec![Expr::Closure {
                    params: "|s|".to_string(),
                    body: Box::new(
                        Expr::atom("s")
                            .method("opacity", vec![Expr::atom("0.5")])
                            .method("corner_radius", vec![Expr::atom("4.0")])
                            .method("background", vec![Expr::atom("Color::hex(0x336699)")]),
                    ),
                }],
            );
        assert_eq!(
            expr.render(4),
            "label(\"x\").build().with_style(|s| {\n\
             \x20       s.opacity(0.5)\n\
             \x20           .corner_radius(4.0)\n\
             \x20           .background(Color::hex(0x336699))\n\
             \x20   })"
        );
    }

    #[test]
    fn nesting_deepens_the_indent_of_every_inner_break() {
        let inner = Expr::call(
            "vstack",
            vec![Expr::Vector(vec![label("Deeply nested inner label")])],
        )
        .method("gap", vec![Expr::atom("Space::Sm")])
        .method0("build");
        let expr = Expr::call("vstack", vec![Expr::Vector(vec![inner])])
            .method("gap", vec![Expr::atom("Space::Lg")])
            .method0("build");
        assert_eq!(
            expr.render(4),
            "vstack(vec![\n\
             \x20       vstack(vec![label(\"Deeply nested inner label\").build()])\n\
             \x20           .gap(Space::Sm)\n\
             \x20           .build(),\n\
             \x20   ])\n\
             \x20   .gap(Space::Lg)\n\
             \x20   .build()"
        );
    }

    #[test]
    fn trailing_block_hangs_after_earlier_arg_when_opening_fits() {
        let expr = Expr::call(
            "component",
            vec![
                Expr::atom("\"shell.nav\""),
                Expr::Block {
                    stmts: vec!["let state = state.clone();".to_string()],
                    tail: Box::new(Expr::Closure {
                        params: "move ||".to_string(),
                        body: Box::new(label("Nav")),
                    }),
                },
            ],
        );
        assert_eq!(
            expr.render(4),
            "component(\"shell.nav\", {\n\
             \x20       let state = state.clone();\n\
             \x20       move || label(\"Nav\").build()\n\
             \x20   })"
        );
    }
}
