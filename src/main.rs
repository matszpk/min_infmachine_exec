use clap::{Parser, Subcommand};
use clap_num::maybe_hex;
use gatesim::*;
use min_infmachine::*;

use std::fs;
use std::io;
use std::io::Write;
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
    #[clap(short = 'T', long, long_help = "Table file.")]
    table: Option<PathBuf>,
    #[clap(
        short = 'm',
        long,
        long_help = "Memory files. Raw memory files to load to machine memory."
    )]
    memory: Vec<PathBuf>,
    #[clap(
        short = 'R',
        long,
        long_help = r##"Reverse mem_address mode. Only applied to memory operations.
Addresses given in same min_infmachine_exec must be reversed to form [reverse_bits(mem_address[0..mem_address_nonzero_bits-1]),1].
If '-M' then this mode option loaded from machine file."##
    )]
    rev_mem_address: bool,
    #[clap(short = 'u', long, value_parser=maybe_hex::<u128>, long_help =
    r##"Memory start addresses to load memories in order (first address for first memory,
second address for second memory...). If not specified then choose address 0.
Address must be aligned to 4-byte word."##)]
    memory_start: Vec<u128>,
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
        long_help = "Memory dump files. Store final memories after execution."
    )]
    memory_dump: Vec<PathBuf>,
    #[arg(
        short = 'p',
        long,
        long_help = "Temp buffer dump file. Store final temp buffer after execution."
    )]
    temp_buffer_dump: Option<PathBuf>,
    #[arg(short = 'r', long, value_parser=maybe_hex::<u128>, long_help = r##"Memory dump starts to store in order
(first address for first memory dump, second for second memory dump,...).
If not specified then choose address 0.
Address must be aligned to 4-byte word."##)]
    memory_dump_start: Vec<u128>,
    #[arg(short = 's', value_parser=maybe_hex::<u128>, long, long_help = r##"Memory dump ends to store
(first address for first memory dump, second for second memory dump,...).
If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    memory_dump_end: Vec<u128>,
    #[arg(
        short = 'O',
        long,
        long_help = "Machine dump file. Store final machine after execution."
    )]
    machine_dump: Option<PathBuf>,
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
    BadAlignment(u128),
    #[error("Bad range: {0}..{1}")]
    BadRange(u128, u128),
    #[error("No end of memory")]
    NoEnd,
    #[error("Out of memory size {0}")]
    OutOfMemorySize(u128),
}

fn load_memory_int(
    machine: &mut MinInfMachine<usize>,
    memory_path: &PathBuf,
    memory_start: Option<u128>,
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
            let v = [
                x[0],
                x.get(1).copied().unwrap_or_default(),
                x.get(2).copied().unwrap_or_default(),
                x.get(3).copied().unwrap_or_default(),
            ];
            u32::from_le_bytes(v)
        })
        .collect::<Vec<u32>>();
    machine.write_memory(
        vec![
            u32::try_from(mem_start & 0xffffffff).unwrap(),
            u32::try_from((mem_start >> 32) & 0xffffffff).unwrap(),
            u32::try_from((mem_start >> 64) & 0xffffffff).unwrap(),
            u32::try_from((mem_start >> 96) & 0xffffffff).unwrap(),
        ],
        &mem,
    );
    Ok(u64::try_from(mem.len()).unwrap() << 2)
}

fn load_memory(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MemoryOpError> {
    for (i, path) in cmd_args.memory.iter().enumerate() {
        let start = cmd_args.memory_start.get(i).copied();
        let length = load_memory_int(machine, path, start)?;
        println!(
            "Loaded memory from {} length: {}",
            start.unwrap_or_default(),
            length
        );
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
            let v = [
                x[0],
                x.get(1).copied().unwrap_or_default(),
                x.get(2).copied().unwrap_or_default(),
                x.get(3).copied().unwrap_or_default(),
            ];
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
    let mut cycle_no = 0;
    while !machine.stopped() {
        let start_time = SystemTime::now();
        let old_mach_cycle_no = machine.cycle_no;
        let cycles_to_exec = if let Some(cycles) = cycles {
            std::cmp::min(
                u64::try_from(cycles as u128 - cycle_no).unwrap(),
                cycles_per_step,
            )
        } else {
            cycles_per_step
        };
        if cycles_to_exec == 0 {
            break;
        }
        machine.execute_cycles(cycles_to_exec);
        cycle_no += machine.cycle_no - old_mach_cycle_no;
        let time = start_time.elapsed().unwrap();
        println!(
            "Cycles: {}, Time: {} s.",
            machine.cycle_no,
            time.as_secs_f64()
        );
    }
    println!(
        "End. Cycles: {}. FuncReturn: {}.",
        machine.cycle_no, machine.func_return
    );
    if machine.stopped() {
        println!("Machine stopped");
    }
    Ok(())
}

fn execute_machine(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), ExecOpError> {
    execute_machine_int(machine, cmd_args.cycles, cmd_args.cycles_per_step)
}

fn execute_machine_predicate<F>(
    machine: &mut MinInfMachine<usize>,
    cycles: Option<u64>,
    cycles_per_step: Option<u64>,
    mut pred: F,
) -> Result<(), ExecOpError>
where
    F: FnMut(&MinInfMachine<usize>) -> bool,
{
    // execute
    let cycles_per_step = cycles_per_step.unwrap_or(DEFAULT_CYCLES_PER_STEP);
    if cycles_per_step == 0 {
        return Err(ExecOpError::BadCyclesPerStep(cycles_per_step));
    }
    let mut cycle_no = 0;
    while !machine.stopped() {
        let start_time = SystemTime::now();
        let old_mach_cycle_no = machine.cycle_no;
        let cycles_to_exec = if let Some(cycles) = cycles {
            std::cmp::min(
                u64::try_from(cycles as u128 - cycle_no).unwrap(),
                cycles_per_step,
            )
        } else {
            cycles_per_step
        };
        if cycles_to_exec == 0 {
            break;
        }
        let (machine_cycle_no, pred_satisified) =
            machine.execute_cycles_with_predicate(cycles_to_exec, &mut pred);
        cycle_no += machine_cycle_no - old_mach_cycle_no;
        let time = start_time.elapsed().unwrap();
        println!(
            "Cycles: {}, Time: {} s.",
            machine.cycle_no,
            time.as_secs_f64()
        );
        if pred_satisified {
            println!("Predicate satisified.");
            break;
        }
    }
    println!(
        "End. Cycles: {}, FuncReturn: {}.",
        machine.cycle_no, machine.func_return
    );
    if machine.stopped() {
        println!("Machine stopped");
    }
    Ok(())
}

fn save_memory_int(
    machine: &mut MinInfMachine<usize>,
    memory_path: &PathBuf,
    memory_dump_start: Option<u128>,
    memory_dump_end: Option<u128>,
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
            u32::try_from((mem_start >> 96) & 0xffffffff).unwrap(),
        ],
        vec![
            u32::try_from(mem_end & 0xffffffff).unwrap(),
            u32::try_from((mem_end >> 32) & 0xffffffff).unwrap(),
            u32::try_from((mem_end >> 64) & 0xffffffff).unwrap(),
            u32::try_from((mem_end >> 96) & 0xffffffff).unwrap(),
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
    for (i, path) in cmd_args.memory_dump.iter().enumerate() {
        let start = cmd_args.memory_dump_start.get(i).copied();
        let end = cmd_args.memory_dump_end.get(i).copied();
        save_memory_int(machine, path, start, end)?;
        println!(
            "Saved memory from {:?} to {:?}",
            start.unwrap_or_default(),
            end.unwrap_or_default()
        );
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
enum MachineDumpError {
    #[error("IOError: {0}")]
    IOError(#[from] std::io::Error),
    #[error("TOML Error: {0}")]
    TOMLError(#[from] toml::ser::Error),
}

fn save_machine_int(
    machine: &mut MinInfMachine<usize>,
    machine_path: &PathBuf,
) -> Result<(), MachineDumpError> {
    fs::write(machine_path, machine.to_toml()?.as_bytes())?;
    Ok(())
}

fn save_machine(
    machine: &mut MinInfMachine<usize>,
    cmd_args: &CommandArgs,
) -> Result<(), MachineDumpError> {
    if let Some(machine_path) = &cmd_args.machine_dump {
        save_machine_int(machine, machine_path)?;
    }
    Ok(())
}

// other commands

fn aligned_memory_size(memory_size: u128) -> u128 {
    if (memory_size & 3) != 0 {
        memory_size + 4 - (memory_size & 3)
    } else {
        memory_size
    }
}

fn cfmtlen(fmt: PrintMemFormat) -> u32 {
    match fmt.num_format {
        PrintMemNumFormat::Binary => fmt.num_len << 3,
        PrintMemNumFormat::Octal => ((fmt.num_len << 3) + 2) / 3,
        PrintMemNumFormat::Decimal => match fmt.num_len {
            1 => 3,
            2 => 5,
            3 => 8,
            4 => 10,
            5 => 13,
            6 => 15,
            7 => 17,
            8 => 20,
            _ => {
                panic!("Unsupported!");
            }
        },
        PrintMemNumFormat::Hex => ((fmt.num_len << 3) + 3) >> 2,
    }
}

fn print_memory_int(
    mut f: impl FnMut(u128, u128) -> Vec<u8>,
    memory_size: u128,
    mut out: impl Write,
    fmt: PrintMemFormat,
    out_width: usize,
    start: u128,
    end: Option<u128>,
) -> Result<(), MemoryOpError> {
    let memory_size = aligned_memory_size(memory_size);
    let end = if let Some(end) = end {
        end
    } else {
        memory_size
    };
    if (start & 3) != 0 {
        return Err(MemoryOpError::BadAlignment(start));
    }
    if (end & 3) != 0 {
        return Err(MemoryOpError::BadAlignment(end));
    }
    if start > end {
        return Err(MemoryOpError::BadRange(start, end));
    }
    if start > memory_size {
        return Err(MemoryOpError::OutOfMemorySize(start));
    }
    if end > memory_size {
        return Err(MemoryOpError::OutOfMemorySize(end));
    }
    let cell_len = (fmt.num_len + fmt.skip_len) as u128;
    let mut pos = start;
    let cfmtlen = cfmtlen(fmt) as usize;
    let cells_per_line = ((out_width - 12) / (cfmtlen + 1)) as u128;
    let (cells_per_line, min_cells_per_line) = if (cell_len & 3) == 1 || (cell_len & 3) == 3 {
        (cells_per_line & !3, 4)
    } else if (cell_len & 3) == 2 {
        (cells_per_line & !1, 2)
    } else {
        (cells_per_line, 1)
    }; // alignment
    let cells_per_line = std::cmp::max(cells_per_line, min_cells_per_line);
    const PRINT_MEM_BUFFER_SIZE: u128 = 64 * 1024;
    let buffer_lines = {
        let mut buffer_lines = PRINT_MEM_BUFFER_SIZE / (cell_len * cells_per_line);
        while ((buffer_lines * cell_len * cells_per_line) & 3) != 0 {
            assert_ne!(buffer_lines, 0);
            buffer_lines -= 1;
        }
        buffer_lines
    };
    let buffer_size = buffer_lines * cell_len * cells_per_line;
    while pos < end {
        use std::fmt::Write;
        let next_pos = std::cmp::min(end, pos.checked_add(buffer_size).unwrap());
        let chunk = f(pos, next_pos);
        let mut line_pos = pos;
        while line_pos < next_pos {
            // print line
            let mut line = String::new();
            let mut col_pos = line_pos;
            let end_line_pos = std::cmp::min(
                next_pos,
                line_pos.checked_add(cells_per_line * cell_len).unwrap(),
            );
            write!(&mut line, "{:010x} ", line_pos).unwrap();
            while col_pos < end_line_pos {
                let mut cell = 0u64;
                // fetch cell
                let chunk_start = usize::try_from(col_pos - pos).unwrap();
                for k in 0..fmt.num_len as usize {
                    if col_pos + u128::try_from(k).unwrap() < end {
                        cell |= u64::from(chunk[chunk_start + k]) << (k << 3);
                    }
                }
                match fmt.num_format {
                    PrintMemNumFormat::Binary => {
                        write!(line, " {1:00$b}", cfmtlen, cell).unwrap();
                    }
                    PrintMemNumFormat::Octal => {
                        write!(line, " {1:00$o}", cfmtlen, cell).unwrap();
                    }
                    PrintMemNumFormat::Decimal => {
                        write!(line, " {1:00$}", cfmtlen, cell).unwrap();
                    }
                    PrintMemNumFormat::Hex => {
                        write!(line, " {1:00$x}", cfmtlen, cell).unwrap();
                    }
                }
                col_pos += cell_len;
            }
            writeln!(out, "{}", line).unwrap();
            line_pos += cell_len * cells_per_line;
        }
        pos = next_pos;
    }
    Ok(())
}

// Iteractive debugger.

#[derive(thiserror::Error, Debug)]
enum DebugOpError {
    #[error("MachineOpError: {0}")]
    MemoryOp(#[from] MemoryOpError),
    #[error("MachineDumpError: {0}")]
    MachineDumpOp(#[from] MachineDumpError),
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
    #[clap(name = "initmem", about = "Initialize memory.")]
    InitializeMemory,
    #[clap(name = "loadmem", about = "Load file content to memory.")]
    LoadMemory(LoadMemoryCmd),
    #[clap(name = "savemem", about = "Save memory content to file.")]
    SaveMemory(SaveMemoryCmd),
    #[clap(name = "loadtempbuf", about = "Load file content to temp buffer.")]
    LoadTempBuffer(LoadTempBufferCmd),
    #[clap(name = "savetempbuf", about = "Save temp buffer content to file.")]
    SaveTempBuffer(SaveTempBufferCmd),
    #[clap(name = "save", about = "Save machine dump to file.")]
    SaveMachine(SaveMachineCmd),
    #[clap(name = "exec", about = "Execute machine.")]
    Execute(ExecuteCmd),
    #[clap(name = "cycle", about = "Execute single cycle.")]
    ExecCycle,
    #[clap(name = "exec_until", about = "Execute machine until.")]
    ExecuteUntil(ExecuteUntilCmd),
    #[clap(name = "mem", about = "Print memory")]
    PrintMemory(PrintMemoryCmd),
    #[clap(name = "state", about = "Print state")]
    PrintState(PrintStateCmd),
    #[clap(name = "memaddr", about = "Print mem address.")]
    PrintMemAddress(PrintMemAddressCmd),
    #[clap(name = "tempbuf", about = "Print temp buffer.")]
    PrintTempBuffer(PrintTempBufferCmd),
    #[clap(name = "putmem", about = "Put memory")]
    PutMemory(PutMemoryCmd),
    #[clap(name = "setmemaddr", about = "Set mem address.")]
    SetMemAddress(SetMemAddressCmd),
    #[clap(name = "settempbuf", about = "Set temp buffer.")]
    SetTempBuffer(SetTempBufferCmd),
    #[clap(name = "revmemaddr", about = "Get rev_mem_address flag.")]
    RevMemAddress,
    #[clap(name = "toggle_revmemaddr", about = "Toggle rev_mem_address flag.")]
    ToggleRevMemAddress,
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
    #[clap(value_parser=maybe_hex::<u128>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u128>,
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
    #[clap(value_parser=maybe_hex::<u128>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u128>,
    #[clap(value_parser=maybe_hex::<u128>, long_help = r##"Memory end address. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    end: Option<u128>,
}

#[derive(Parser)]
struct SaveTempBufferCmd {
    #[clap(help = "Temp buffer file to store.")]
    path: PathBuf,
}

#[derive(Parser)]
struct SaveMachineCmd {
    #[clap(help = "Machine file to store.")]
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
struct ExecuteUntilCmd {
    #[clap(
        long_help = r##"Expression that returns non-zero value if execution should be stopped.
IMPORTANT: Constant MUST be given in decimal format.
Special variables:
* ma_pos - mem_address position
* tb_pos - temp buffer position
* ma0,ma1,... - mem_address 32-bit words
* tb0,tb1,... - temp buffer 32-bit words
* s0,s1,... - state 32-bit words
"##
    )]
    expr: String,
    #[clap(
        long_help = "Maximal number of cycles to execute. If not specified then run until stop."
    )]
    cycles: Option<u64>,
}

#[derive(Parser)]
struct PrintMemoryCmd {
    #[clap(value_parser=maybe_hex::<u128>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: Option<u128>,
    #[clap(value_parser=maybe_hex::<u128>, long_help = r##"Memory end address. If not specified then choose end of memory.
Address must be aligned to 4-byte word."##)]
    end: Option<u128>,
    #[clap(
        long_help = r##"Print number format. Format in specified form: {num_fmt}{num_len}[:skip_len]:
num_fmt: format of number: 'b' - binary, 'o' - octal, 'd' - decimal, 'x' - hexadecimal.
num_len: length of number in bytes. Range: 1..=8.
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
num_len: length of number in bytes. Range: 1..=8.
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
num_len: length of number in bytes. Range: 1..=8.
skip_len: skip specified bytes after number.
If not specified then choose 'x1'.
"##
    )]
    format: Option<PrintMemFormat>,
}

#[derive(Parser)]
struct SetMemAddressCmd {
    #[clap(
        value_parser=maybe_hex::<u32>,
        long_help = r##"Content to put in decimal or hexadecimal in dwords list
"##
    )]
    content: Vec<u32>,
}

#[derive(Parser)]
struct SetTempBufferCmd {
    #[clap(
        value_parser=maybe_hex::<u32>,
        long_help = r##"Content to put in decimal or hexadecimal in dwords list
"##
    )]
    content: Vec<u32>,
}

#[derive(Parser)]
struct PrintStateCmd {
    #[clap(
        help = r##"Print number format. Format in specified form: {num_fmt}{num_len}[:skip_len]:
num_fmt: format of number: 'b' - binary, 'o' - octal, 'd' - decimal, 'x' - hexadecimal.
num_len: length of number in bytes. Range: 0..=8.
skip_len: skip specified bytes after number.
If not specified then choose 'x1'."##
    )]
    format: Option<PrintMemFormat>,
}

#[derive(Parser)]
struct PutMemoryCmd {
    #[clap(value_parser=maybe_hex::<u128>, long_help = r##"Memory start address. If not specified then choose 0.
Address must be aligned to 4-byte word."##)]
    start: u128,
    #[clap(
        value_parser=maybe_hex::<u32>,
        long_help = r##"Content to put in decimal or hexadecimal in dwords list
"##
    )]
    content: Vec<u32>,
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

fn exec_until_create_context(machine: &MinInfMachine<usize>) -> expression_engine::Context {
    use expression_engine::{create_context, Value};
    let state = machine.state();
    let state_dwords = state
        .chunks(32)
        .map(|v| (0..v.len()).fold(0, |a, b| a | (u32::from(v[b]) << b)))
        .collect::<Vec<_>>();
    create_context!(
        "ma_pos" => machine.mem_address_pos,
        "ma0" => machine.mem_address.get(0).copied().unwrap_or_default(),
        "ma1" => machine.mem_address.get(1).copied().unwrap_or_default(),
        "ma2" => machine.mem_address.get(2).copied().unwrap_or_default(),
        "ma3" => machine.mem_address.get(3).copied().unwrap_or_default(),
        "ma4" => machine.mem_address.get(4).copied().unwrap_or_default(),
        "ma5" => machine.mem_address.get(5).copied().unwrap_or_default(),
        "ma6" => machine.mem_address.get(6).copied().unwrap_or_default(),
        "ma7" => machine.mem_address.get(7).copied().unwrap_or_default(),
        "ma8" => machine.mem_address.get(8).copied().unwrap_or_default(),
        "ma9" => machine.mem_address.get(9).copied().unwrap_or_default(),
        "tb_pos" => machine.temp_buffer_pos,
        "tb0" => machine.temp_buffer.get(0).copied().unwrap_or_default(),
        "tb1" => machine.temp_buffer.get(1).copied().unwrap_or_default(),
        "tb2" => machine.temp_buffer.get(2).copied().unwrap_or_default(),
        "tb3" => machine.temp_buffer.get(3).copied().unwrap_or_default(),
        "tb4" => machine.temp_buffer.get(4).copied().unwrap_or_default(),
        "tb5" => machine.temp_buffer.get(5).copied().unwrap_or_default(),
        "tb6" => machine.temp_buffer.get(6).copied().unwrap_or_default(),
        "tb7" => machine.temp_buffer.get(7).copied().unwrap_or_default(),
        "tb8" => machine.temp_buffer.get(8).copied().unwrap_or_default(),
        "tb9" => machine.temp_buffer.get(9).copied().unwrap_or_default(),
        "tb10" => machine.temp_buffer.get(10).copied().unwrap_or_default(),
        "tb11" => machine.temp_buffer.get(11).copied().unwrap_or_default(),
        "tb12" => machine.temp_buffer.get(12).copied().unwrap_or_default(),
        "tb13" => machine.temp_buffer.get(13).copied().unwrap_or_default(),
        "tb14" => machine.temp_buffer.get(14).copied().unwrap_or_default(),
        "tb15" => machine.temp_buffer.get(15).copied().unwrap_or_default(),
        "tb16" => machine.temp_buffer.get(16).copied().unwrap_or_default(),
        "tb17" => machine.temp_buffer.get(17).copied().unwrap_or_default(),
        "tb18" => machine.temp_buffer.get(18).copied().unwrap_or_default(),
        "tb19" => machine.temp_buffer.get(19).copied().unwrap_or_default(),
        "tb20" => machine.temp_buffer.get(20).copied().unwrap_or_default(),
        "tb21" => machine.temp_buffer.get(21).copied().unwrap_or_default(),
        "tb22" => machine.temp_buffer.get(22).copied().unwrap_or_default(),
        "tb23" => machine.temp_buffer.get(23).copied().unwrap_or_default(),
        "tb24" => machine.temp_buffer.get(24).copied().unwrap_or_default(),
        "tb25" => machine.temp_buffer.get(25).copied().unwrap_or_default(),
        "tb26" => machine.temp_buffer.get(26).copied().unwrap_or_default(),
        "tb27" => machine.temp_buffer.get(27).copied().unwrap_or_default(),
        "tb28" => machine.temp_buffer.get(28).copied().unwrap_or_default(),
        "tb29" => machine.temp_buffer.get(29).copied().unwrap_or_default(),
        "s0" => state_dwords.get(0).copied().unwrap_or_default(),
        "s1" => state_dwords.get(1).copied().unwrap_or_default(),
        "s2" => state_dwords.get(2).copied().unwrap_or_default(),
        "s3" => state_dwords.get(3).copied().unwrap_or_default(),
        "s4" => state_dwords.get(4).copied().unwrap_or_default(),
        "s5" => state_dwords.get(5).copied().unwrap_or_default(),
        "s6" => state_dwords.get(6).copied().unwrap_or_default(),
        "s7" => state_dwords.get(7).copied().unwrap_or_default(),
        "s8" => state_dwords.get(8).copied().unwrap_or_default(),
        "s9" => state_dwords.get(9).copied().unwrap_or_default(),
        "s10" => state_dwords.get(10).copied().unwrap_or_default(),
        "s11" => state_dwords.get(11).copied().unwrap_or_default(),
        "s12" => state_dwords.get(12).copied().unwrap_or_default(),
        "s13" => state_dwords.get(13).copied().unwrap_or_default(),
        "s14" => state_dwords.get(14).copied().unwrap_or_default(),
        "s15" => state_dwords.get(15).copied().unwrap_or_default(),
    )
}

fn machine_predicate_for_expression(expr: &str, machine: &MinInfMachine<usize>) -> bool {
    use expression_engine::Value;
    let context = exec_until_create_context(machine);
    if let Ok(r) = expression_engine::execute(expr, context) {
        r == Value::from(true)
    } else {
        eprintln!("Failed expression: {}", expr);
        true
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
            println!("Initialize state of machine...");
            machine.init_state();
        }
        DebugCommands::InitializeMemory => {
            println!("Initialize machine memory...");
            machine.init_memory();
        }
        DebugCommands::LoadMemory(args) => {
            let length = load_memory_int(machine, &args.path, args.start)?;
            println!("Loaded memory length: {}", length);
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
        DebugCommands::SaveMachine(args) => {
            save_machine_int(machine, &args.path)?;
        }
        DebugCommands::Execute(args) => {
            execute_machine_int(machine, args.cycles, Some(debug_setup.cycles_per_step))?;
        }
        DebugCommands::ExecCycle => {
            execute_machine_int(machine, Some(1), Some(debug_setup.cycles_per_step))?;
        }
        DebugCommands::ExecuteUntil(args) => {
            execute_machine_predicate(
                machine,
                args.cycles,
                Some(debug_setup.cycles_per_step),
                |machine| machine_predicate_for_expression(&args.expr, machine),
            )?;
        }
        DebugCommands::PrintMemory(args) => {
            let memory_size = u128::MAX - 4;
            print_memory_int(
                |s, e| {
                    let s = s << 3;
                    let e = e << 3;
                    machine
                        .read_memory(
                            vec![
                                u32::try_from(s & 0xffffffff).unwrap(),
                                u32::try_from((s >> 32) & 0xffffffff).unwrap(),
                                u32::try_from((s >> 64) & 0xffffffff).unwrap(),
                                u32::try_from(s >> 96).unwrap(),
                            ],
                            vec![
                                u32::try_from(e & 0xffffffff).unwrap(),
                                u32::try_from((e >> 32) & 0xffffffff).unwrap(),
                                u32::try_from((e >> 64) & 0xffffffff).unwrap(),
                                u32::try_from(e >> 96).unwrap(),
                            ],
                        )
                        .into_iter()
                        .map(|x| x.to_le_bytes())
                        .flatten()
                        .collect::<Vec<_>>()
                },
                memory_size,
                io::stdout(),
                args.format.unwrap_or_default(),
                debug_setup.output_width,
                args.start.unwrap_or_default(),
                Some(args.end.unwrap_or(args.start.unwrap_or_default() + 0x10000)),
            )?;
        }
        DebugCommands::PrintMemAddress(args) => {
            println!("MemAddressPos: {}", machine.mem_address_pos);
            let memory_size = u64::try_from(machine.mem_address.len() << 2).unwrap();
            if memory_size != 0 {
                print_memory_int(
                    |s, e| {
                        let s = usize::try_from(s >> 2).unwrap();
                        let e = usize::try_from(e >> 2).unwrap();
                        machine.mem_address[s..e]
                            .into_iter()
                            .map(|x| x.to_le_bytes())
                            .flatten()
                            .collect::<Vec<_>>()
                    },
                    memory_size as u128,
                    io::stdout(),
                    args.format.unwrap_or_default(),
                    debug_setup.output_width,
                    args.start.unwrap_or_default() as u128,
                    args.end.map(|x| x as u128),
                )?;
            } else {
                println!("0000000000  0");
            }
        }
        DebugCommands::PrintTempBuffer(args) => {
            println!("TempBufferPos: {}", machine.temp_buffer_pos);
            let memory_size = u64::try_from(machine.temp_buffer.len() << 2).unwrap();
            if memory_size != 0 {
                print_memory_int(
                    |s, e| {
                        let s = usize::try_from(s >> 2).unwrap();
                        let e = usize::try_from(e >> 2).unwrap();
                        machine.temp_buffer[s..e]
                            .into_iter()
                            .map(|x| x.to_le_bytes())
                            .flatten()
                            .collect::<Vec<_>>()
                    },
                    memory_size as u128,
                    io::stdout(),
                    args.format.unwrap_or_default(),
                    debug_setup.output_width,
                    args.start.unwrap_or_default() as u128,
                    args.end.map(|x| x as u128),
                )?;
            } else {
                println!("0000000000  0");
            }
        }
        DebugCommands::PrintState(args) => {
            let state = machine.state();
            let state_dwords = state
                .chunks(32)
                .map(|v| (0..v.len()).fold(0, |a, b| a | (u32::from(v[b]) << b)))
                .collect::<Vec<_>>();
            let memory_size = u64::try_from(state_dwords.len() << 2).unwrap();
            print_memory_int(
                |s, e| {
                    let s = usize::try_from(s >> 2).unwrap();
                    let e = usize::try_from(e >> 2).unwrap();
                    state_dwords[s..e]
                        .into_iter()
                        .map(|x| x.to_le_bytes())
                        .flatten()
                        .collect::<Vec<_>>()
                },
                memory_size as u128,
                io::stdout(),
                args.format.unwrap_or_default(),
                debug_setup.output_width,
                0,
                Some(u128::try_from(state_dwords.len()).unwrap() << 2),
            )?;
        }
        DebugCommands::PutMemory(args) => {
            let start = (args.start as u128) << 3;
            if (start & 31) != 0 {
                return Err(MemoryOpError::BadAlignment(args.start as u128).into());
            }
            machine.write_memory(
                vec![
                    u32::try_from(start & 0xffffffff).unwrap(),
                    u32::try_from((start >> 32) & 0xffffffff).unwrap(),
                    u32::try_from((start >> 64) & 0xffffffff).unwrap(),
                    u32::try_from(start >> 96).unwrap(),
                ],
                &args.content,
            );
        }
        DebugCommands::SetMemAddress(args) => {
            machine.mem_address = args.content.clone();
        }
        DebugCommands::SetTempBuffer(args) => {
            machine.temp_buffer = args.content.clone();
        }
        DebugCommands::RevMemAddress => {
            println!("RevMemAddress flag: {}", machine.rev_mem_address());
        }
        DebugCommands::ToggleRevMemAddress => {
            machine.toggle_rev_mem_address();
            println!("RevMemAddress flag toggled: {}", machine.rev_mem_address());
        }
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
    'a: loop {
        match rl.readline(">> ") {
            Ok(line) => {
                rl.add_history_entry(line.clone())?;
                let lines = line.split('\n');
                for line in lines {
                    if let Some(mut args) = shlex::split(&line) {
                        if !args.is_empty() {
                            args.insert(0, "".to_string());
                            match DebugParser::try_parse_from(args) {
                                Ok(debug_cmd) => {
                                    match machine_debug_process_command(
                                        machine,
                                        debug_cmd.command,
                                        &mut debug_setup,
                                    ) {
                                        Ok(false) => {
                                            break 'a;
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
        MinInfMachine::new_with_rev_mem_address(circuit, cmd_args.rev_mem_address)?
    } else if let Some(ref table_path) = cmd_args.table {
        let table_str = fs::read_to_string(table_path)?;
        let mut table = Vec::<u64>::new();
        let mut number_str: Option<String> = None;
        for c in table_str.chars() {
            if c.is_digit(10) {
                if let Some(ns) = &mut number_str {
                    ns.push(c);
                } else {
                    number_str = Some(String::from(c));
                }
            } else {
                if let Some(ns) = number_str.take() {
                    table.push(ns.parse()?);
                }
            }
        }
        if let Some(ns) = number_str.take() {
            table.push(ns.parse()?);
        }
        MinInfMachine::new_with_table_with_rev_mem_address(table, cmd_args.rev_mem_address)?
    } else if let Some(ref machine_path) = cmd_args.machine {
        let machine_str = fs::read_to_string(machine_path)?;
        MinInfMachine::from_toml(&machine_str)?
    } else {
        panic!("Not supplied circuit or machine");
    };
    load_memory(&mut machine, &cmd_args)?;
    load_temp_buffer(&mut machine, &cmd_args)?;
    if cmd_args.debug_mode {
        debug_machine(&mut machine, &cmd_args)?;
    } else {
        execute_machine(&mut machine, &cmd_args)?;
        save_memory(&mut machine, &cmd_args)?;
        save_temp_buffer(&mut machine, &cmd_args)?;
        save_machine(&mut machine, &cmd_args)?;
    }
    Ok(())
}
