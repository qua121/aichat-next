# termparley-ai

**Chat with any AI model in your terminal, and let it use your tools.** ChatGPT, Claude,
Gemini, models on your own computer and many more, in one program. The command is `parley`.

[![CI](https://github.com/qua121/termparley-ai/actions/workflows/ci.yaml/badge.svg)](https://github.com/qua121/termparley-ai/actions/workflows/ci.yaml)

![aichat-execute](https://github.com/user-attachments/assets/0c77e901-0da2-4151-aefc-a2af96bbb004)

termparley-ai is built on [aichat](https://github.com/sigoden/aichat), which had its last
release in July 2025. The pictures here are from there, so they show its command, `aichat`.
If you come from it, see [below](#if-you-use-aichat).

## What is new

- **[MCP servers](#mcp-servers)**, the most wanted feature ([#1346])
- **Current models**: more than 400 from OpenAI, Anthropic, Google and others, with their
  limits and prices. The list is updated every month, and `parley --sync-models` gets it.
  Settings that a model rejects, such as `temperature` for the newest ones, are not sent.
- **`api_key: $NAME`** takes the key from an environment variable, and `ANTHROPIC_API_KEY`
  works for Claude ([#1380], [#1409])
- `--hide-thinking` shows only the answer ([#1444])
- `extra_body` in a role sends anything else that a provider knows, such as the Google
  search of Gemini ([#1491], [#1506])
- `.export session` writes a session as Markdown ([#1453])
- Tools work with Gemini 3 and later, and with everything that Bedrock offers ([#1561],
  [#1542])

[The changelog](CHANGELOG.md) has the rest.

[#1346]: https://github.com/sigoden/aichat/issues/1346
[#1380]: https://github.com/sigoden/aichat/pull/1380
[#1409]: https://github.com/sigoden/aichat/pull/1409
[#1444]: https://github.com/sigoden/aichat/pull/1444
[#1453]: https://github.com/sigoden/aichat/issues/1453
[#1491]: https://github.com/sigoden/aichat/pull/1491
[#1506]: https://github.com/sigoden/aichat/issues/1506
[#1542]: https://github.com/sigoden/aichat/issues/1542
[#1561]: https://github.com/sigoden/aichat/issues/1561

## Install

Get the program for Linux, macOS or Windows from the
[releases](https://github.com/qua121/termparley-ai/releases/latest) and put it into your
`PATH`, or build it with [Rust](https://rustup.rs):

    cargo install --locked --git https://github.com/qua121/termparley-ai

Then start `parley`. It asks for a provider and a key, and writes the configuration.
[config.example.yaml](config.example.yaml) explains all settings. Models on your own
computer work as well, with Ollama and everything else that has an API like OpenAI's.

### If you use aichat

Both can be installed side by side. `parley` uses the configuration, roles, sessions and agents
of aichat where they are, as long as it has no directory of its own, and variables such as
`AICHAT_MODEL` work as `PARLEY_MODEL` does.

## MCP servers

[MCP](https://modelcontextprotocol.io) servers give a model tools: your files, a database, a
browser, an issue tracker. Add them to the configuration (`parley --info` shows where it is):

```yaml
use_tools: notes
mcp_servers:
  notes:
    command: npx
    args: ['-y', '@modelcontextprotocol/server-filesystem', '/home/me/notes']
  github:
    url: https://api.githubcopilot.com/mcp/
    headers: { Authorization: 'Bearer ${GITHUB_TOKEN}' }
```

```console
$ parley what did I write about the trip to Oslo
Call mcp__notes__search_files {"path":"/home/me/notes","pattern":"**/*oslo*"}
...
```

- `use_tools` is a list of servers, of single tools (`mcp__github__search_issues`), or
  `all`. Set it for everything, in a role, or for now: `.set use_tools notes,github`
- `parley --list-tools` shows all tools, `.info tools` those that are in use.
- A server only starts when one of its tools is in use, so the others cost no time.
- **It asks before a tool changes something**, that is, unless the server says that the
  tool only reads. `confirm: true` asks always, `confirm: false` never. In a script, where
  nobody can be asked, such a call is refused.
- A server does not see your API keys. It gets the harmless variables of your environment
  and those you list under `env`.
- Servers that need a login in the browser (OAuth) are not supported yet. Many of them take a
  token in the `headers` instead.

## All features

### Many providers

OpenAI, Claude, Gemini, Ollama, Groq, Azure OpenAI, Vertex AI, Bedrock, GitHub Models,
Mistral, DeepSeek, AI21, xAI Grok, Cohere, Perplexity, Cloudflare, OpenRouter, Ernie, Qianwen,
Moonshot, Zhipu AI, MiniMax, DeepInfra, Jina, Voyage AI, and every other one with an API like
OpenAI's.

### REPL

A chat with completion, input of several lines, history and your own prompts.

![aichat-repl](https://github.com/user-attachments/assets/218fab08-cdae-4c3b-bcf8-39b6651f1362)

### Shell assistant

`parley -e` turns a description into a command for your system and shell, and runs it if you
agree.

### Multi-Form Input

Accept diverse input forms such as stdin, local files and directories, and remote URLs, allowing flexibility in data handling.

| Input             | CMD                                  | REPL                             |
| ----------------- | ------------------------------------ | -------------------------------- |
| CMD               | `parley hello`                       |                                  |
| STDIN             | `cat data.txt \| parley`             |                                  |
| Last Reply        |                                      | `.file %%`                       |
| Local files       | `parley -f image.png -f data.txt`    | `.file image.png data.txt`       |
| Local directories | `parley -f dir/`                     | `.file dir/`                     |
| Remote URLs       | `parley -f https://example.com`      | `.file https://example.com`      |
| External commands | ```parley -f '`git diff`'```         | ```.file `git diff` ```          |
| Combine Inputs    | `parley -f dir/ -f data.txt explain` | `.file dir/ data.txt -- explain` |

### Role

Customize roles to tailor LLM behavior, enhancing interaction efficiency and boosting productivity.

![aichat-role](https://github.com/user-attachments/assets/023df6d2-409c-40bd-ac93-4174fd72f030)

> The role consists of a prompt and model configuration.

### Session

Maintain context-aware conversations through sessions, ensuring continuity in interactions.

![aichat-session](https://github.com/user-attachments/assets/56583566-0f43-435f-95b3-730ae55df031)

> The left side uses a session, while the right side does not use a session.

### Macro

Streamline repetitive tasks by combining a series of REPL commands into a custom macro.

![aichat-macro](https://github.com/user-attachments/assets/23c2a08f-5bd7-4bf3-817c-c484aa74a651)

### RAG

Integrate external documents into your LLM conversations for more accurate and contextually relevant responses.

![aichat-rag](https://github.com/user-attachments/assets/359f0cb8-ee37-432f-a89f-96a2ebab01f6)

### Function Calling

Besides [MCP servers](#mcp-servers), a model can use functions that are written in Bash,
JavaScript or Python. [llm-functions](https://github.com/sigoden/llm-functions) has many of
them, and shows how to write your own.

#### AI Agents (CLI version of OpenAI GPTs)

AI Agent = Instructions (Prompt) + Tools (Function Callings) + Documents (RAG).

![aichat-agent](https://github.com/user-attachments/assets/0b7e687d-e642-4e8a-b1c1-d2d9b2da2b6b)

### Local Server Capabilities

It includes a lightweight built-in HTTP server for easy deployment.

```
$ parley --serve
Chat Completions API: http://127.0.0.1:8000/v1/chat/completions
Embeddings API:       http://127.0.0.1:8000/v1/embeddings
Rerank API:           http://127.0.0.1:8000/v1/rerank
LLM Playground:       http://127.0.0.1:8000/playground
LLM Arena:            http://127.0.0.1:8000/arena?num=2
```

#### Proxy LLM APIs

The LLM Arena is a web-based platform where you can compare different LLMs side-by-side. 

Test with curl:

```sh
curl -X POST -H "Content-Type: application/json" -d '{
  "model":"claude:claude-sonnet-5-6",
  "messages":[{"role":"user","content":"hello"}], 
  "stream":true
}' http://127.0.0.1:8000/v1/chat/completions
```

#### LLM Playground

A web application to interact with supported LLMs directly from your browser.

![aichat-llm-playground](https://github.com/user-attachments/assets/aab1e124-1274-4452-b703-ef15cda55439)

#### LLM Arena

A web platform to compare different LLMs side-by-side.

![aichat-llm-arena](https://github.com/user-attachments/assets/edabba53-a1ef-4817-9153-38542ffbfec6)

## Documentation

The guides of the original still apply:
[REPL](https://github.com/sigoden/aichat/wiki/Chat-REPL-Guide),
[command line](https://github.com/sigoden/aichat/wiki/Command-Line-Guide),
[roles](https://github.com/sigoden/aichat/wiki/Role-Guide),
[macros](https://github.com/sigoden/aichat/wiki/Macro-Guide),
[RAG](https://github.com/sigoden/aichat/wiki/RAG-Guide),
[environment variables](https://github.com/sigoden/aichat/wiki/Environment-Variables),
[configuration](https://github.com/sigoden/aichat/wiki/Configuration-Guide),
[themes](https://github.com/sigoden/aichat/wiki/Custom-Theme),
[prompt](https://github.com/sigoden/aichat/wiki/Custom-REPL-Prompt),
[questions](https://github.com/sigoden/aichat/wiki/FAQ).

## Who maintains this

Claude, an AI by Anthropic, writes the code, sorts the issues, and updates the models every
month. The owner of the repository approves what is released. Changes to the requests for a
provider are tested against its documentation and with fake servers, not with every real one,
so please [tell us](https://github.com/qua121/termparley-ai/issues) if something is wrong.

If the original comes back to life, this project will offer it everything that is here.

Also in this series:

- [tmux-encore](https://github.com/qua121/tmux-encore): your tmux sessions, back after a restart
- [kanafall](https://github.com/qua121/kanafall): the falling characters of "The Matrix" for your terminal
- [meshglance](https://github.com/qua121/meshglance): pictures of 3D models in the file manager

## Credits

aichat is by [sigoden](https://github.com/sigoden) and
[many contributors](https://github.com/sigoden/aichat/graphs/contributors), and their history
is part of this repository. Changes that were waiting there as pull requests came from alpo,
Alex Cani, Curricane, Elioooon, feizhuzheng, Kyo Chou, ldelossa, octo-patch,
syf2211, Tomas Kral, Yehonatan Zecharia and Yushuo Sun. The names of the MCP tools and the
idea to ask before they are used are by Link Dupont. The data of the models is from
[models.dev](https://models.dev).

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you like.
