use anyhow::{Result, bail};

use crate::bridge::{has_program, run_command};
use crate::cli::TemplatesCmd;
use crate::project::{ProjectContext, find_workspace_root};

/// The template source list, relative to a framework checkout. The checkout's
/// `just templates-sources` prints this file, and its template recipes read it.
const SOURCES: &str = "miniextendr-cli/template-sources.tsv";

pub fn dispatch(cmd: &TemplatesCmd, ctx: &ProjectContext, quiet: bool) -> Result<()> {
    // A framework checkout holds the source list and the justfile that reads it.
    let checkout = find_workspace_root(&ctx.root)
        .filter(|ws| ws.join(SOURCES).is_file() && ws.join("justfile").is_file());
    let (action, recipe) = match cmd {
        TemplatesCmd::Check => ("check", "templates-check"),
        TemplatesCmd::Approve => ("approve", "templates-approve"),
        TemplatesCmd::Sources => {
            match &checkout {
                Some(ws) => print!("{}", std::fs::read_to_string(ws.join(SOURCES))?),
                None => print!("{}", include_str!("../../template-sources.tsv")),
            }
            return Ok(());
        }
    };
    let Some(ws) = checkout else {
        bail!(
            "`miniextendr dev templates {action}` runs inside a miniextendr framework checkout, \
             and none was found from {}: no workspace root with {SOURCES} and a justfile.",
            ctx.root.display()
        );
    };
    if !has_program("just") {
        bail!(
            "just not found. `miniextendr dev templates {action}` runs `just {recipe}` \
             in the framework checkout; install just to use it."
        );
    }
    run_command("just", &["--justfile", "justfile", recipe], &ws, quiet)?;
    Ok(())
}
