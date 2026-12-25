#!/usr/bin/env python3
"""Updates the chat models in models.yaml with the data of https://models.dev (MIT).

    git clone --depth 1 https://github.com/sst/models.dev /tmp/models.dev
    scripts/update-models.py /tmp/models.dev

Everything that is not a chat model of the providers below stays as it is, and so do
variants with a `real_name`, as long as their model still exists. Needs Python 3.11.
"""

import datetime
import pathlib
import re
import sys
import tomllib

# our name: (their name, the API that we use)
PROVIDERS = {
    "openai": ("openai", "chat-completions"),
    "gemini": ("google", "generate-content"),
    "claude": ("anthropic", "messages"),
    "mistral": ("mistral", "chat-completions"),
    "xai": ("xai", "chat-completions"),
    "perplexity": ("perplexity", "chat-completions"),
    "groq": ("groq", "chat-completions"),
    "vertexai": ("google-vertex", None),
    "bedrock": ("amazon-bedrock", None),
    "moonshot": ("moonshotai", "chat-completions"),
    "deepseek": ("deepseek", "chat-completions"),
    "zhipuai": ("zhipuai", "chat-completions"),
    "minimax": ("minimax", "chat-completions"),
    "openrouter": ("openrouter", "chat-completions"),
    "deepinfra": ("deepinfra", "chat-completions"),
}
# These need a special API, or do not answer with text.
SPECIAL = re.compile(
    r"tts|transcri|whisper|audio|realtime|live|image|imagine|video|veo|embed|moderation|ocr|voice|speech"
    r"|robotics|deep-research|search-api|computer-use|decision|guard|healthcare|cyber|daybreak|omni|lyria"
    r"|nano-banana|legal|customtools|multi-agent|pegasus"
)
# They offer nearly everything, so we take what is new and can use tools.
RESELLERS = {"openrouter", "deepinfra"}
RESELLER_DAYS = 180
# Claude has to be told how long an answer may be. Thinking counts, too.
CLAUDE_MAX_OUTPUT = 32000


def merged(base, special):
    """A dictionary in which the values of `special` win."""
    result = dict(base)
    for key, value in special.items():
        old = result.get(key)
        result[key] = merged(old, value) if isinstance(old, dict) and isinstance(value, dict) else value
    return result


def read_model(root, path):
    data = tomllib.loads(path.read_text())
    if base := data.get("base_model"):
        data = merged(read_model(root, root / "models" / f"{base}.toml"), data)
    return data


def supports(data, name):
    value = data.get("capabilities", {}).get(name)
    return value.get("supported", False) if isinstance(value, dict) else value


def price(data, kind):
    value = data.get("cost", {}).get("text", {}).get(kind, {}).get("price")
    return None if value is None else f"{value:g}"


def entry(provider, name, data):
    """The lines of one model, or None if it is not a chat model that we can use."""
    limit, modalities = data.get("limit", {}), data.get("modalities", {})
    if (
        data.get("status") == "deprecated"
        or "text" not in modalities.get("output", [])
        or "text" not in modalities.get("input", [])
        or SPECIAL.search(name)
    ):
        return None
    api = PROVIDERS[provider][1]
    if api and data.get("api") and api not in data["api"]:
        return None
    if provider == "openai" and name.endswith("-pro") and "chat-completions" not in data.get("api", {}):
        return None  # only with their Responses API
    if provider == "vertexai" and not name.startswith(("claude-", "gemini-")):
        return None
    if provider == "bedrock" and not name.startswith("us."):
        return None  # the same models, in other regions
    if provider in RESELLERS and re.search("[:~]", name):
        return None
    is_claude = "claude" in name and provider in ("claude", "vertexai", "bedrock")
    max_output = limit.get("output")
    if is_claude and max_output:
        max_output = min(max_output, CLAUDE_MAX_OUTPUT)
    lines = [
        f"    - name: {name}",
        f"      max_input_tokens: {limit.get('input') or limit.get('context')}",
        f"      max_output_tokens: {max_output}" if max_output else None,
        "      require_max_tokens: true" if is_claude else None,
        f"      input_price: {price(data, 'input')}" if price(data, "input") else None,
        f"      output_price: {price(data, 'output')}" if price(data, "output") else None,
        "      supports_vision: true" if any(v.startswith("image") for v in modalities["input"]) else None,
        "      supports_function_calling: true" if supports(data, "tools") else None,
    ]
    # `null` takes a setting out of the request.
    unsupported = [v for v in ("temperature", "top_p") if data.get("capabilities", {}).get(v) is False]
    if provider == "openai" and supports(data, "reasoning"):
        unsupported.insert(0, "max_tokens")  # max_completion_tokens is sent instead
    if unsupported:
        lines += ["      patch:", "        body:"]
        section = {"bedrock": "inferenceConfig", "gemini": "generationConfig", "vertexai": "generationConfig"}
        if provider in section and not (is_claude and provider == "vertexai"):
            lines.append(f"          {section[provider]}:")
            lines += [f"            {'topP' if v == 'top_p' else v}: null" for v in unsupported]
        else:
            lines += [f"          {v}: null" for v in unsupported]
    return "\n".join(v for v in lines if v)


def field(text, name):
    found = re.search(rf"^    (?:- |  ){name}: (.+)$", text, re.M)
    return found and found[1].strip("'\"")


def update(provider, block, root):
    directory = root / "providers" / PROVIDERS[provider][0] / "models"
    new = []
    for path in directory.rglob("*.toml"):
        name = path.relative_to(directory).as_posix().removesuffix(".toml").removesuffix("@default")
        data = read_model(root, path)
        if text := entry(provider, name, data):
            new.append((data.get("release_date", ""), name, text))
    if not new:
        return block, 0
    if provider in RESELLERS:
        newest = datetime.date.fromisoformat(max(v[0] for v in new))
        oldest = (newest - datetime.timedelta(days=RESELLER_DAYS)).isoformat()
        new = [v for v in new if v[0] >= oldest and field(v[2], "supports_function_calling")]
    # the newest first, and of the same day the larger one, which costs more
    new.sort(key=lambda v: (v[0], float(field(v[2], "output_price") or 0), v[1]), reverse=True)
    if provider == "vertexai":  # Claude has to be enabled there first
        new.sort(key=lambda v: v[1].startswith("claude-"))

    head, *old = re.split(r"(?=^    - name: )", block, flags=re.M)
    old = [v.rstrip("\n") for v in old]
    result = []
    for _, name, text in new:
        result.append(text)
        result += [v for v in old if field(v, "real_name") == name]
    result += [v for v in old if field(v, "type") not in (None, "chat")]
    return head + "\n".join(result) + "\n", len(new)


def main():
    root = pathlib.Path(sys.argv[1])
    file = pathlib.Path(__file__).parent.parent / "models.yaml"
    # Each block starts with "- provider:". The comments before it belong to it.
    blocks = re.split(r"(?=^(?:#.*\n)*- provider: )", file.read_text(), flags=re.M)
    for i, block in enumerate(blocks):
        provider = re.search(r"^- provider: (\S+)", block, re.M)
        if provider and provider[1] in PROVIDERS:
            text, count = update(provider[1], block.rstrip("\n") + "\n", root)
            blocks[i] = text + ("\n" if i + 1 < len(blocks) else "")
            print(f"{provider[1]}: {count or 'NO'} chat models")
    file.write_text("".join(blocks))


if __name__ == "__main__":
    main()
