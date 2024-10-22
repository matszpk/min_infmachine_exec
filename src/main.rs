use clap::{Parser, Subcommand};
use clap_num::maybe_hex;
use gatesim::*;
use min_infmachine::*;

use std::fs;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::SystemTime;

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
    #[arg(short = 'D', long, long_help = "Interactive debugger.")]
    debug_mode: bool,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PrintMemNumFormat {
    Binary,
    Octal,
    Decimal,
    #[default]
    Hex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PrintMemFormat {
    num_len: u32,  // in bytes
    skip_len: u32, // in bytes
    num_format: PrintMemNumFormat,
}

impl Default for PrintMemFormat {
    fn default() -> Self {
        Self {
            num_len: 1,
            skip_len: 0,
            num_format: PrintMemNumFormat::default(),
        }
    }
}

impl FromStr for PrintMemFormat {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let mut pfmt = PrintMemFormat::default();
        pfmt.num_format = match s.chars().next() {
            Some('b') => PrintMemNumFormat::Binary,
            Some('o') => PrintMemNumFormat::Octal,
            Some('d') => PrintMemNumFormat::Decimal,
            Some('x') => PrintMemNumFormat::Hex,
            _ => {
                return Err("Unknown exec type".to_string());
            }
        };
        let r = &s[1..];
        let (d1, d2) = if let Some(p) = r.find(':') {
            (&r[0..p], &r[p + 1..])
        } else {
            (&r[0..], &r[0..0])
        };
        pfmt.num_len = u32::from_str(d1).map_err(|e| e.to_string())?;
        if !d2.is_empty() {
            pfmt.skip_len = u32::from_str(d2).map_err(|e| e.to_string())?;
        }
        if pfmt.num_len == 0 {
            return Err("Wrong number length".to_string());
        }
        if pfmt.num_len > 8 {
            return Err("Number length is too big".to_string());
        }
        Ok(pfmt)
    }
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

fn load_memory_int(
    machine: &mut MinInfMachine<usize>,
    memory_path: &PathBuf,
    memory_start: Option<u64>,
) -> Result<u64, MemoryOpError> {
    // put memory to machine
    let mem = fs::read(memory_path)?;
    let mem_start_bytes = memory_start.unwrap_or_default();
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
    Ok(u64::try_from(mem.len()).unwrap() << 2)
}

fn load_memory(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(memory_path) = &cmd_args.memory {
        let end = load_memory_int(machine, memory_path, cmd_args.memory_start)?;
        println!("Loaded memory end: {}", end);
    }
    Ok(())
}

fn load_temp_buffer_int(
    machine: &mut MinInfMachine<usize>,
    temp_buffer_path: &PathBuf,
) -> Result<u64, MemoryOpError> {
    // put memory to machine
    let mem = fs::read(temp_buffer_path)?;
    machine.temp_buffer = mem
        .chunks(4)
        .map(|x| {
            let v = [x[0], x[1], x[2], x[3]];
            u32::from_le_bytes(v)
        })
        .collect::<Vec<u32>>();
    Ok(u64::try_from(machine.temp_buffer.len()).unwrap() << 2)
}

fn load_temp_buffer(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(temp_buffer_path) = &cmd_args.temp_buffer {
        let end = load_temp_buffer_int(machine, temp_buffer_path)?;
        println!("Loaded temp buffer end: {}", end);
    }
    Ok(())
}

#[derive(thiserror::Error, Debug)]
enum ExecOpError {
    #[error("Bad Cycles per step: {0}")]
    BadCyclesPerStep(u64),
}

const DEFAULT_CYCLES_PER_STEP: u64 = 1000;

fn execute_machine_int(
    machine: &mut MinInfMachine<usize>,
    cycles: Option<u64>,
    cycles_per_step: Option<u64>,
) -> Result<(), ExecOpError> {
    // execute
    let cycles_per_step = cycles_per_step.unwrap_or(DEFAULT_CYCLES_PER_STEP);
    if cycles_per_step == 0 {
        return Err(ExecOpError::BadCyclesPerStep(cycles_per_step));
    }
    while !machine.stopped() {
        let start_time = SystemTime::now();
        let cycles_to_exec = if let Some(cycles) = cycles {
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
        let time = start_time.elapsed().unwrap();
        println!(
            "Cycles: {}, Time: {} s.",
            machine.cycle_no,
            time.as_secs_f64()
        );
    }
    println!("End. Cycles: {}", machine.cycle_no);
    Ok(())
}

fn execute_machine(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), ExecOpError> {
    execute_machine_int(machine, cmd_args.cycles, cmd_args.cycles_per_step)
}

fn save_memory_int(
    machine: &mut MinInfMachine<usize>,
    memory_path: &PathBuf,
    memory_dump_start: Option<u64>,
    memory_dump_end: Option<u64>,
) -> Result<(), MemoryOpError> {
    // put memory to machine
    let mem_start_bytes = memory_dump_start.unwrap_or_default();
    let mem_end_bytes = if let Some(dump_end) = memory_dump_end {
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
    Ok(())
}

fn save_memory(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(memory_path) = &cmd_args.memory_dump {
        save_memory_int(
            machine,
            memory_path,
            cmd_args.memory_dump_start,
            cmd_args.memory_dump_end,
        )?;
    }
    Ok(())
}

fn save_temp_buffer_int(
    machine: &mut MinInfMachine<usize>,
    temp_buffer_path: &PathBuf,
) -> Result<(), MemoryOpError> {
    // put memory to machine
    let mem = machine
        .temp_buffer
        .iter()
        .copied()
        .map(|x| x.to_le_bytes())
        .flatten()
        .collect::<Vec<_>>();
    fs::write(temp_buffer_path, &mem)?;
    Ok(())
}

fn save_temp_buffer(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    if let Some(temp_buffer_path) = &cmd_args.temp_buffer_dump {
        save_temp_buffer_int(machine, temp_buffer_path)?;
    }
    Ok(())
}

#[derive(thiserror::Error, Debug)]
enum DebugOpError {
    #[error("MachineOpError: {0}")]
    MemoryOp(#[from] MemoryOpError),
    #[error("ExecOpError: {0}")]
    ExecOp(#[from] ExecOpError),
    #[error("ReadLineError: {0}")]
    ReadLine(#[from] rustyline::error::ReadlineError),
}

#[derive(Parser)]
#[clap(author, version, about, long_about = None)]
#[clap(propagate_version = true)]
struct DebugParser {
    #[clap(subcommand)]
    command: DebugCommands,
}

#[derive(Subcommand)]
enum DebugCommands {
    #[clap(name = "init", about = "Initialize machine with its memory.")]
    Initialize,
    #[clap(
        name = "init_state",
        about = "Initialize machine state without machine memory."
    )]
    InitializeState,
    #[clap(name = "loadmem", about = "Load file content to memory.")]
    LoadMemory(LoadMemoryCmd),
    #[clap(name = "savemem", about = "Save memory content to file.")]
    SaveMemory(SaveMemoryCmd),
    #[clap(name = "loadtempbuf", about = "Load file content to temp buffer.")]
    LoadTempBuffer(LoadTempBufferCmd),
    #[clap(name = "savetempbuf", about = "Save temp buffer content to file.")]
    SaveTempBuffer(SaveTempBufferCmd),
    #[clap(name = "exec", about = "Execute machine.")]
    Execute(ExecuteCmd),
    #[clap(name = "cycle", about = "Execute single cycle.")]
    ExecCycle,
    #[clap(name = "mem", about = "Print memory")]
    PrintMemory(PrintMemoryCmd),
    #[clap(name = "states", about = "Print states")]
    PrintState(PrintStateCmd),
    #[clap(name = "memaddr", about = "Print mem address.")]
    PrintMemAddress(PrintMemAddressCmd),
    #[clap(name = "tempbuf", about = "Print temp buffer.")]
    PrintTempBuffer(PrintTempBufferCmd),
    #[clap(
        name = "width",
        about = "Set output width. Impact of printing commands."
    )]
    OutputWidth(OutputWidthCmd),
    #[clap(name = "cycles_per_step", about = "Set cycles per step.")]
    CyclesPerStep(CyclesPerStepCmd),
    #[clap(about = "Exit")]
    Exit,
}

#[derive(Parser)]
struct OutputWidthCmd {
    #[clap(help = "Output width in characters at terminal.")]
    width: usize,
}

#[derive(Parser)]
struct CyclesPerStepCmd {
    #[clap(help = "Cycles per step to execute.")]
    cycles_per_step: u64,
}

#[derive(Parser)]
struct LoadMemoryCmd {
    #[clap(long_help = "Memory file to load.")]
    path: PathBuf,
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u64>,
}

#[derive(Parser)]
struct LoadTempBufferCmd {
    #[clap(long_help = "Temp buffer file to load.")]
    path: PathBuf,
}

#[derive(Parser)]
struct SaveMemoryCmd {
    #[clap(help = "Memory file to store.")]
    path: PathBuf,
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u64>,
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory end address. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    end: Option<u64>,
}

#[derive(Parser)]
struct SaveTempBufferCmd {
    #[clap(help = "Temp buffer file to store.")]
    path: PathBuf,
}

#[derive(Parser)]
struct ExecuteCmd {
    #[clap(
        long_help = "Maximal number of cycles to execute. If not specified then run until stop."
    )]
    cycles: Option<u64>,
}

#[derive(Parser)]
struct PrintMemoryCmd {
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u64>,
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory end address. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    end: Option<u64>,
    #[clap(
        long_help = r##"Print number format. Format in specified form: {num_fmt}{num_len}[:skip_len]:
num_fmt: format of number: 'b' - binary, 'o' - octal, 'd' - decimal, 'x' - hexadecimal.
num_len: length of number in bytes. Range: 0..8.
skip_len: skip specified bytes after number.
If not specified then choose 'x1'.
"##
    )]
    format: Option<PrintMemFormat>,
}

#[derive(Parser)]
struct PrintMemAddressCmd {
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory address start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u64>,
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Memory address end address. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    end: Option<u64>,
    #[clap(
        long_help = r##"Print number format. Format in specified form: {num_fmt}{num_len}[:skip_len]:
num_fmt: format of number: 'b' - binary, 'o' - octal, 'd' - decimal, 'x' - hexadecimal.
num_len: length of number in bytes. Range: 0..8.
skip_len: skip specified bytes after number.
If not specified then choose 'x1'.
"##
    )]
    format: Option<PrintMemFormat>,
}

#[derive(Parser)]
struct PrintTempBufferCmd {
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Temp buffer start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u64>,
    #[clap(value_parser=maybe_hex::<u64>, long_help = r##"Temp buffer end address. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    end: Option<u64>,
    #[clap(
        long_help = r##"Print number format. Format in specified form: {num_fmt}{num_len}[:skip_len]:
num_fmt: format of number: 'b' - binary, 'o' - octal, 'd' - decimal, 'x' - hexadecimal.
num_len: length of number in bytes. Range: 0..8.
skip_len: skip specified bytes after number.
If not specified then choose 'x1'.
"##
    )]
    format: Option<PrintMemFormat>,
}

#[derive(Parser)]
struct PrintStateCmd {
    #[clap(
        help = r##"Print number format. Format in specified form: {num_fmt}{num_len}[:skip_len]:
num_fmt: format of number: 'b' - binary, 'o' - octal, 'd' - decimal, 'x' - hexadecimal.
num_len: length of number in bytes. Range: 0..8.
skip_len: skip specified bytes after number.
If not specified then choose 'x1'."##
    )]
    format: Option<PrintMemFormat>,
}

#[derive(Clone, Copy)]
struct DebugSetup {
    output_width: usize,
    cycles_per_step: u64,
}

impl DebugSetup {
    fn new(cycles_per_step: u64) -> Self {
        Self {
            output_width: 80,
            cycles_per_step,
        }
    }
}

fn machine_debug_process_command(
    machine: &mut MinInfMachine<usize>,
    debug_cmd: DebugCommands,
    debug_setup: &mut DebugSetup,
) -> Result<bool, DebugOpError> {
    match debug_cmd {
        DebugCommands::Initialize => {
            println!("Initialize machine...");
            machine.init();
        }
        DebugCommands::InitializeState => {
            println!("Initialize states of machine...");
            machine.init_state();
        }
        DebugCommands::LoadMemory(args) => {
            let end = load_memory_int(machine, &args.path, args.start)?;
            println!("Loaded memory end: {}", end);
        }
        DebugCommands::SaveMemory(args) => {
            save_memory_int(machine, &args.path, args.start, args.end)?;
        }
        DebugCommands::LoadTempBuffer(args) => {
            let end = load_temp_buffer_int(machine, &args.path)?;
            println!("Loaded temp buffer end: {}", end);
        }
        DebugCommands::SaveTempBuffer(args) => {
            save_temp_buffer_int(machine, &args.path)?;
        }
        DebugCommands::Execute(args) => {
            execute_machine_int(machine, args.cycles, Some(debug_setup.cycles_per_step))?;
        }
        DebugCommands::ExecCycle => {
            execute_machine_int(machine, Some(1), Some(debug_setup.cycles_per_step))?;
        }
        DebugCommands::PrintMemory(args) => {}
        DebugCommands::PrintMemAddress(args) => {}
        DebugCommands::PrintTempBuffer(args) => {}
        DebugCommands::PrintState(args) => {}
        DebugCommands::CyclesPerStep(args) => {
            println!("Old cycles per step: {}", debug_setup.cycles_per_step);
            if args.cycles_per_step >= 1 {
                debug_setup.cycles_per_step = args.cycles_per_step;
            } else {
                println!("Minimal cycles per step is 1. Set cycles per step to 1.");
                debug_setup.cycles_per_step = 1;
            }
        }
        DebugCommands::OutputWidth(args) => {
            println!("Old output width: {}", debug_setup.output_width);
            if args.width >= 30 {
                debug_setup.output_width = args.width;
            } else {
                println!("Minimal output width is 30. Set output width to 30.");
                debug_setup.output_width = 30;
            }
        }
        DebugCommands::Exit => return Ok(false),
    }
    Ok(true)
}

fn debug_machine(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), DebugOpError> {
    let mut debug_setup = DebugSetup::new(std::cmp::max(
        1,
        cmd_args.cycles_per_step.unwrap_or(DEFAULT_CYCLES_PER_STEP),
    ));
    // interactive mode
    let mut rl = rustyline::DefaultEditor::new()?;
    loop {
        match rl.readline(">> ") {
            Ok(line) => {
                rl.add_history_entry(line.clone())?;
                if let Some(mut args) = shlex::split(&line) {
                    if !args.is_empty() {
                        args.insert(0, "t".to_string());
                        match DebugParser::try_parse_from(args) {
                            Ok(debug_cmd) => {
                                match machine_debug_process_command(
                                    machine,
                                    debug_cmd.command,
                                    &mut debug_setup,
                                ) {
                                    Ok(false) => {
                                        break;
                                    }
                                    Ok(true) => {}
                                    Err(e) => {
                                        eprintln!("{}", e);
                                    }
                                }
                            }
                            Err(e) => {
                                eprintln!("{}", e);
                            }
                        }
                    }
                } else {
                    eprintln!("Invalid quoting");
                }
            }
            Err(_) => {
                println!("End of input");
                break;
            }
        }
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
    if cmd_args.debug_mode {
    } else {
        execute_machine(&mut machine, &cmd_args)?;
        save_memory(&mut machine, &cmd_args)?;
        save_temp_buffer(&mut machine, &cmd_args)?;
    }
    Ok(())
}
