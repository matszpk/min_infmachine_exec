## Min_InfMachine Exec

This is program to execute and debug the Minimalistic Infinite Machines (min_infmachine).
Typical usage of program is:

```
min_infmachine -M my_machine.toml -o memdump0
```

The command above runs machine from `my_machine.toml` and store final main memory dump to file.

To debug machine just can enter similar command:

```
min_infmachine -D -M my_machine.toml
```

This command loads machine from `my_machine.toml` and run interactive debugger.

Other command line options:

* -M, --machine machine.toml - loads machine from TOML file.
* -T, --table table - loads machine transition table from text file
   (values of entries are numbers that can delimited by and other characters).
* -C, --circuit circuit - loads transition circuit from file (in the Gate System format).
* -m, --memory MEMORY - loads binary file to main memory of machine.
* -u, --memory-start START - start address where memory fille will be loaded.
* -D, --debug-mode - enables interactive debugger.
* -c, --cycles CYCLES - set maximal number of cycles to execute.
* -S, --cycles-per-step CYCLES - set cycles per step execution.
* -o, --memory-dump MEMORY - save final (after execution) main memory to file.
* -r, --memory-dump-start START - start address from memory will be saved.
* -O, --machine-dump DUMP - store machine after execution to file.

Rest of commands available in command help (enter command `min_infmachine --help`).

### Interactive debugger.

After run program in debugger mode, program just show prompt and waits for user commands.
It provides similar interface to Unix shell and it provides command history.
It possible to get help about commands by using `help` command.
Help for given command is available by command `help COMMAND` or `COMMAND --help` where
`COMMAND` is name of command.

Typical commands in debugger mode.
* `exit` - exits from debugger.

List of all commands available in debugger help.
