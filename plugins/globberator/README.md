# Globberator agent skills

Five optional skills for 3D creatures and GLB files. Technical details remain in the installed version's `guide`, `help`, `find` and `describe`; use skills together, individually, or not at all.

## Local test

Install a matching Globberator CLI separately and put it on PATH. No bundled executable or automatic install. Check `globberator --version` and `globberator guide start`; main builds may report the same version as an older release, so verify the build you're using.

For Claude Code, validate and load the plugin directory without publishing:

```sh
claude plugin validate /absolute/path/to/plugins/globberator --strict
cd /absolute/path/to/asset-project
claude --plugin-dir /absolute/path/to/plugins/globberator
```

Open `/mcp` to confirm the Globberator server. Use a dedicated writable asset project, not the home or filesystem root. If necessary set `GLOBBERATOR_PROJECT` explicitly to that chosen project in the launcher environment. The plugin does not set broader read roots or bypass project safeguards.

The stdio server requires a local installed executable; cloud-only Claude.ai cannot run it. Local Desktop Cowork may support stdio, but this does not establish that every host is tested. In any compatible agent skills host, copy only the five `skills/*/SKILL.md` directories into its normal skills location and use the installed CLI or configured MCP. If a command is unavailable, use the matching technical guide or update the CLI rather than guess. MIT; see repository LICENSE.
