//! The command line of `pyrite-cli`, as Bash completes it (`--completions bash`).

use std::collections::BTreeSet;

use pyrite_engine::Session;
use pyrite_engine::completions::Takes::{Anything, Folder, Nothing, OneOf};
use pyrite_engine::completions::{Flag, Operands, Program, Subcommand};
use pyrite_engine::model::Document;

const VERBOSE: Flag = Flag("--verbose", Nothing);
const VAULT: Flag = Flag("--vault", Folder);
const VAULT_HERE: Flag = Flag("--vault-here", Nothing);
const NO_VAULT: Flag = Flag("--no-vault", Nothing);
const AUTHOR: Flag = Flag("--author", Anything);

/// The completion script, with the command ids of this build.
pub fn bash() -> String {
    let session = Session::new(Document::new());
    let ids: Vec<&str> = session.registry().all().iter().map(|c| c.id).collect();
    // `commands` takes an id or an area, the part before the id's first dot.
    let ids_and_areas: BTreeSet<&str> =
        ids.iter().flat_map(|id| [*id, id.split_once('.').map_or(*id, |(area, _)| area)]).collect();
    let ids_and_areas: Vec<&str> = ids_and_areas.into_iter().collect();
    let run_flags = [
        Flag("--file", Anything),
        Flag("--sample", Nothing),
        VAULT,
        VAULT_HERE,
        NO_VAULT,
        Flag("--cmd", OneOf(&ids)),
        Flag("--save", Anything),
        Flag("--print", Nothing),
        AUTHOR,
        VERBOSE,
    ];
    let subcommands = [
        Subcommand {
            name: "commands",
            flags: &[Flag("--summary", Nothing), Flag("--json", Nothing), VERBOSE],
            operands: Operands::OneOf(&ids_and_areas),
        },
        Subcommand { name: "run", flags: &run_flags, operands: Operands::Nothing },
        Subcommand { name: "convert", flags: &[VERBOSE], operands: Operands::Files },
        Subcommand { name: "inspect", flags: &[VERBOSE], operands: Operands::Files },
        Subcommand { name: "parity", flags: &[Flag("--markdown", Nothing), VERBOSE], operands: Operands::Nothing },
        Subcommand {
            name: "mcp",
            flags: &[
                Flag("--read-root", Folder),
                Flag("--write-root", Folder),
                AUTHOR,
                VAULT,
                VAULT_HERE,
                NO_VAULT,
                VERBOSE,
            ],
            operands: Operands::Nothing,
        },
        Subcommand { name: "acp", flags: &[VAULT, VAULT_HERE, VERBOSE], operands: Operands::Nothing },
        Subcommand {
            name: "serve",
            flags: &[Flag("--control", Anything), VAULT, VAULT_HERE, NO_VAULT, VERBOSE],
            operands: Operands::Nothing,
        },
        Subcommand { name: "help", flags: &[], operands: Operands::Nothing },
    ];
    let flags = [Flag("--completions", OneOf(&["bash"])), Flag("--help", Nothing), VERBOSE, Flag("--version", Nothing)];
    Program { name: "pyrite-cli", flags: &flags, subcommands: &subcommands }.bash()
}
