# Globberator CLI for agents

Extract the entire archive. Keep the executable beside library/ and add its
directory to PATH. From the extracted directory you can also substitute
`./globberator` on Linux or `.\globberator.exe` in PowerShell.

Run these from a writable project directory with Globberator on PATH.

```sh
globberator --version
globberator help
globberator search hoof
globberator new --name Scout --template quadruped --out scout.json
globberator animations list scout.json
globberator build scout.json --out game
```

Commands return JSON on stdout except help and version. Check exit status
and read stderr for errors. Use fresh output paths. Inspect the exported
GLB and play its clips before delivery. The examples directory includes
Beagle, moth and ray recipes. Set GLOBBERATOR_LIBRARY to an absolute library
directory to override discovery. GLOBBERATOR_HOME points to its parent.

For an MCP client, use the executable's absolute path as the command and
`["mcp"]` as arguments. The server uses stdio. Use absolute project paths.

Core generation needs no Python, Cargo or Blender. Video export needs
FFmpeg on PATH. Optional Khronos validation and Blender workflows require
additional tools from https://github.com/nsb1014/globberator.
