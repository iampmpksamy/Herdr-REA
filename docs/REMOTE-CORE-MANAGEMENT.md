# Remote core management

Herdr REA never installs, upgrades, stops or replaces a remote herdr-core by itself.

| Situation | What happens | Who acts |
|---|---|---|
| Machine has no core | `hc machine add` reports it; the add flow shows the command with `--install` | the person, in their terminal |
| Remote core older than local | Settings → Machines shows **Update**; clicking runs `hc machine update <name>` (terminals kept) | the person |
| Remote core newer | works; nothing offered | — |
| A different core answers (machine rebuilt) | sidebar offers Connect (forget old identity, pair again) | the person |
| Detection | `hc machine ls --json` gives each machine's `version`; Diagnose also reports `hc --version` found on the remote PATH | automatic, read-only |

Remote terminals belong to the remote core: closing Herdr REA, removing the machine from the list,
or losing the network leaves them running there.

Tested: detection (0.1.18 remote vs 0.1.22 local). Not tested by design: Update / install on the
person's server (would replace their runtime; the brief forbids doing it silently).
