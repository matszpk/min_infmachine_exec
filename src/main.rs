use clap::{Parser, Subcommand};
use clap_num::maybe_hex;

use std::path::PathBuf;

#[derive(Parser, Debug)]
#[clap(author, version, about, long_about = None)]
#[clap(propagate_version = true)]
struct CommandArgs {
    #[clap(long_help = "Circuit file.")]
    circuit: PathBuf,
    #[clap(long_help = "Memory file. Raw memory file to load to machine memory.")]
    memory: Option<PathBuf>,
    #[clap(value_parser=maybe_hex::<u64>, long_help =
    r##"Memory start address to load memory. If not specified then choose address 0.
Addres must be aligned to 4-byte word."##)]
    memory_start: Option<u64>,
    #[arg(
        short = 'c',
        long,
        long_help = r##"Set maximal number of cycles to execute.
If not specified then execute all cycles to stop machine."##
    )]
    cycles: Option<u64>,
    #[arg(short = 'S', long, long_help = "Set cycles per step of execution.")]
    cycles_per_step: Option<u64>,
    #[arg(
        short = 'o',
        long,
        long_help = "Memory dump file. Store final memory after execution."
    )]
    memory_dump: Option<PathBuf>,
    #[arg(short = 'r', long, value_parser=maybe_hex::<u64>, long_help = r##"Memory dump start to store. If not specified then choose address 0.
Addres must be aligned to 4-byte word."##)]
    memory_dump_start: Option<u64>,
    #[arg(short = 's', value_parser=maybe_hex::<u64>, long, long_help = r##"Memory dump end to store. If not specified then choose end of memory.
Addres must be aligned to 4-byte word."##)]
    memory_dump_end: Option<u64>,
}

#[derive(thiserror::Error, Debug)]
enum MemoryOpError {
    #[error("IOError: {0}")]
    IOError(#[from] std::io::Error),
    #[error("Bad alignment: {0}")]
    BadAlignment(u64),
    #[error("Out of memory size: {0}")]
    OutOfMemorySize(u64),
    #[error("Bad range: {0}..{1}")]
    BadRange(u64, u64),
}

fn main() {
    let cmd_args = CommandArgs::parse();
}
