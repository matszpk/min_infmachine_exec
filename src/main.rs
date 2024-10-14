use clap::Parser;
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
    #[clap(short = 'M', long, long_help = "Machine file.")]
    machine: Option<PathBuf>,
    #[clap(short = 'C', long, long_help = "Circuit file.")]
    circuit: Option<PathBuf>,
    #[clap(
        short = 'm',
        long,
        long_help = "Memory file. Raw memory file to load to machine memory."
    )]
    memory: Option<PathBuf>,
    #[clap(short = 'u', long, value_parser=maybe_hex::<u64>, long_help =
    r##"Memory start address to load memory. If not specified then choose address 0.
Address must be aligned to 4-byte word."##)]
    memory_start: Option<u64>,
    #[clap(
        short = 't',
        long,
        long_help = "Temp buffer file. Raw memory file to load to machine temp buffer."
    )]
    temp_buffer: Option<PathBuf>,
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
    #[arg(
        short = 'p',
        long,
        long_help = "Temp buffer dump file. Store final temp buffer after execution."
    )]
    temp_buffer_dump: Option<PathBuf>,
    #[arg(short = 'r', long, value_parser=maybe_hex::<u64>, long_help = r##"Memory dump start to store. If not specified then choose address 0.
Address must be aligned to 4-byte word."##)]
    memory_dump_start: Option<u64>,
    #[arg(short = 's', value_parser=maybe_hex::<u64>, long, long_help = r##"Memory dump end to store. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    memory_dump_end: Option<u64>,
}

#[derive(thiserror::Error, Debug)]
enum MemoryOpError {
    #[error("IOError: {0}")]
    IOError(#[from] std::io::Error),
    #[error("Bad alignment: {0}")]
    BadAlignment(u64),
    #[error("Bad range: {0}..{1}")]
    BadRange(u64, u64),
    #[error("No end of memory")]
    NoEnd,
}

fn load_memory(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(memory_path) = &cmd_args.memory {
        // put memory to machine
        let mem = fs::read(memory_path)?;
        let mem_start_bytes = cmd_args.memory_start.unwrap_or_default();
        let mem_start = (mem_start_bytes as u128) << 3;
        if (mem_start & 31) != 0 {
            return Err(MemoryOpError::BadAlignment(mem_start_bytes));
        }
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
                u32::try_from((mem_start >> 32) & 0xffffffff).unwrap(),
                u32::try_from((mem_start >> 64) & 0xffffffff).unwrap(),
            ],
            &mem,
        );
    }
    Ok(())
}

fn load_temp_buffer(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(temp_buffer_path) = &cmd_args.temp_buffer {
        // put memory to machine
        let mem = fs::read(temp_buffer_path)?;
        machine.temp_buffer = mem
            .chunks(4)
            .map(|x| {
                let v = [x[0], x[1], x[2], x[3]];
                u32::from_le_bytes(v)
            })
            .collect::<Vec<u32>>();
    }
    Ok(())
}

#[derive(thiserror::Error, Debug)]
enum ExecOpError {
    #[error("Bad Cycles per step: {0}")]
    BadCyclesPerStep(u64),
}

fn execute_machine(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), ExecOpError> {
    // execute
    let cycles_per_step = cmd_args.cycles_per_step.unwrap_or(1000);
    if cycles_per_step == 0 {
        return Err(ExecOpError::BadCyclesPerStep(cycles_per_step));
    }
    while !machine.stopped() {
        let cycles_to_exec = if let Some(cycles) = cmd_args.cycles {
            std::cmp::min(
                u64::try_from(cycles as u128 - machine.cycle_no).unwrap(),
                cycles_per_step,
            )
        } else {
            cycles_per_step
        };
        if cycles_to_exec == 0 {
            break;
        }
        machine.execute_cycles(cycles_to_exec);
        println!("Cycles: {}", machine.cycle_no);
    }
    println!("End. Cycles: {}", machine.cycle_no);
    Ok(())
}

fn save_memory(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(memory_path) = &cmd_args.memory_dump {
        // put memory to machine
        let mem_start_bytes = cmd_args.memory_dump_start.unwrap_or_default();
        let mem_end_bytes = if let Some(dump_end) = cmd_args.memory_dump_end {
            dump_end
        } else {
            return Err(MemoryOpError::NoEnd);
        };
        if mem_start_bytes > mem_end_bytes {
            return Err(MemoryOpError::BadRange(mem_start_bytes, mem_end_bytes));
        }
        let mem_start = (mem_start_bytes as u128) << 3;
        let mem_end = (mem_end_bytes as u128) << 3;
        if (mem_start & 31) != 0 {
            return Err(MemoryOpError::BadAlignment(mem_start_bytes));
        }
        if (mem_end & 31) != 0 {
            return Err(MemoryOpError::BadAlignment(mem_end_bytes));
        }
        let mut mem = machine.read_memory(
            vec![
                u32::try_from(mem_start & 0xffffffff).unwrap(),
                u32::try_from((mem_start >> 32) & 0xffffffff).unwrap(),
                u32::try_from((mem_start >> 64) & 0xffffffff).unwrap(),
            ],
            vec![
                u32::try_from(mem_end & 0xffffffff).unwrap(),
                u32::try_from((mem_end >> 32) & 0xffffffff).unwrap(),
                u32::try_from((mem_end >> 64) & 0xffffffff).unwrap(),
            ],
        );
        let mem = mem
            .drain(..)
            .map(|x| x.to_le_bytes())
            .flatten()
            .collect::<Vec<_>>();
        fs::write(memory_path, mem)?;
    }
    Ok(())
}

fn save_temp_buffer(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(temp_buffer_path) = &cmd_args.temp_buffer_dump {
        // put memory to machine
        let mem = machine
            .temp_buffer
            .iter()
            .copied()
            .map(|x| x.to_le_bytes())
            .flatten()
            .collect::<Vec<_>>();
        fs::write(temp_buffer_path, &mem)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cmd_args = CommandArgs::parse();
    let mut machine = if let Some(ref circuit_path) = cmd_args.circuit {
        let circuit_str = fs::read_to_string(circuit_path)?;
        let circuit = Circuit::<usize>::from_str(&circuit_str)?;
        MinInfMachine::new(circuit)?
    } else if let Some(ref machine_path) = cmd_args.machine {
        let machine_str = fs::read_to_string(machine_path)?;
        MinInfMachine::from_toml(&machine_str)?
    } else {
        panic!("Not supplied circuit or machine");
    };
    load_memory(&mut machine, &cmd_args)?;
    load_temp_buffer(&mut machine, &cmd_args)?;
    execute_machine(&mut machine, &cmd_args)?;
    save_memory(&mut machine, &cmd_args)?;
    save_temp_buffer(&mut machine, &cmd_args)?;
    Ok(())
}
