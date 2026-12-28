# Changelog

Numbers are issues and pull requests of
[sigoden/aichat](https://github.com/sigoden/aichat/issues).

### 0.31.0, 2026-12-26

The first release of termparley-ai, which is built on aichat 0.30.0 and what was changed there
until February 2026. The command is `parley`. It uses the configuration of aichat, if there is
one, and variables such as `AICHAT_MODEL`.

**New**

- Tools of MCP servers, which are programs or addresses. (1346, 1427)
- `--list-tools` and `.info tools`
- `--hide-thinking`, also as a setting (1444)
- `extra_body` in a role (1491, 1506)
- `.export session` (1453, 1532)
- `api_key: $NAME` or `${NAME}`, and the same for the other settings of a client (1380)
- `ANTHROPIC_API_KEY` and `ANTHROPIC_API_BASE` (1409)
- The models of December 2026. Their list is made with a script from now on. (1445, 1459,
  1514, 1515, 1520, 1539)

**Fixed**

- Gemini 3 and later: calls of tools failed because a signature was missing. (1561, 1565)
- Gemini: tools whose parameters use more of JSON schema than Gemini knows
- Bedrock: results of tools that are not objects (1542, 1553), and models with an ARN (1473)
- Claude: errors in the middle of an answer, such as "overloaded", are shown. (1463, 1513)
- APIs that number calls of tools in an unusual way (1496)
- APIs that stream unless they are told not to (1511)
- The thinking of Qwen 3.6, which has no opening tag (1530)
- `-f *.txt` uses all files, not only the first. (1451, 1509)
- `$EDITOR` can have arguments, and is used without a setting. (1527, 1533)
- `--info` takes `cmd_prelude` into account. (1534)
- Spaces around an API key are ignored. (1481, 1552)
- Commands can be read on a light background. (1475, 1512)
- No crash in a terminal without a width

Compared to the original, `cargo install aichat` and the packages are not from here, and
releases do not go to crates.io.
