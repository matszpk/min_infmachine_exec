use clap::{Parser, Subcommand};
use clap_num::maybe_hex;
use gatesim::*;
use min_infmachine::*;

use std::fs;
use std::path::PathBuf;
use std::str::FromStr;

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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cmd_args = CommandArgs::parse();
    let circuit = {
        let circuit_str = fs::read_to_string(cmd_args.circuit)?;
        Circuit::<usize>::from_str(&circuit_str)?
    };
    let mut machine = MinInfMachine::new(circuit)?;
    if let Some(memory_path) = cmd_args.memory {
        // put memory to machine
        let mem = fs::read(memory_path)?;
        let mem_start = cmd_args.memory_start.unwrap_or_default() >> 2;
        let mem = mem
            .chunks(4)
            .map(|x| {
                let v = [x[0], x[1], x[2], x[3]];
                u32::from_le_bytes(v)
            })
            .collect::<Vec<u32>>();
        machine.write_memory(
            vec![
                u32::try_from(mem_start & 0xffffffff).unwrap(),
                u32::try_from(mem_start >> 32).unwrap(),
            ],
            &mem,
        );
    }
    // execute
    while !machine.stopped() {
        let cycles_per_step = cmd_args.cycles_per_step.unwrap_or(1000);
        machine.execute_cycles(cycles_per_step);
        println!("Cycles: {}", machine.cycle_no);
    }
    // write memory
    if let Some(memory_dump_path) = cmd_args.memory_dump {}
    Ok(())
}
