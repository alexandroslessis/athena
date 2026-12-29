# Providers and models

Athena talks to any server that speaks the OpenAI chat API (`/v1/chat/completions`). Athena calls
such a server an **endpoint**. You can have several, and pick a model from any of them per thread.

## To add an endpoint

1. Open **Settings ▸ Providers** and press **Add endpoint** (on the first start, the welcome page
   has the same form).
2. Fill in:
   - **Name:** anything you like ("Local Ollama").
   - **Base URL:** the server's address, starting with `http://` or `https://`. The `/v1` at the
     end may be left out; testing finds it.
   - **Default model:** the model new threads start with on this endpoint (may be empty).
   - **API key:** only if the server needs one. Leave it empty for a server on your own machine.
   - **Context window** and **Daily request limit:** optional, see below.
   - **Ask the server for its models:** on by default. Off: only the default model is offered.
3. Press **Test connection**. It asks the server for its models with what you typed and says what
   it found.
4. Press **Add endpoint**. The endpoint new threads use carries the **Default** badge; to make
   another one the default, press **Make default** on its row (the welcome page makes its first
   endpoint the default for you).

Common base URLs:

| Server | Base URL | Key |
|---|---|---|
| Ollama | `http://localhost:11434/v1` | none |
| LM Studio (its local server switched on) | `http://localhost:1234/v1` | none |
| llama.cpp (`llama-server`) | `http://localhost:8080/v1` (or the `--port` you gave it) | none, unless you started it with `--api-key` |
| OpenRouter | `https://openrouter.ai/api/v1` | your OpenRouter key |

A server on another computer (any address but `localhost` or `127.0.0.1`) is treated as one that
needs a key: without one, Athena does not ask it for its models (the picker offers only its
**Default model**) and skips it as a fallback. If your server needs no key, type any text as the
key; a server that has no key of its own ignores it.

## Where the API key goes

The key is stored in **Windows Credential Manager** (under the name `athena`, one entry per
endpoint), never in a file. The app shows it back only masked ("Key sk-f…0000"). To change it,
press **Edit** on the endpoint and type the new key; leaving the field empty keeps the stored one.
**Remove** deletes the endpoint and its stored key.

## To change an endpoint

Press **Edit** on its row in **Settings ▸ Providers**, change what you need, press **Test
connection** if you changed the URL or the key, then **Save changes**. You can rename an endpoint
at any time: **Usage** and **Settings ▸ Models** show its new name (a removed endpoint keeps its
last name there). The fields are the ones above:

- **Context window:** the size, in tokens, Athena uses for every model of this endpoint, over what
  the server says. Set it when long threads are cut short or compressed too early. To set it for one
  model only, use **Settings ▸ Models ▸ Context window** ([below](#context-window-per-model)).
- **Daily request limit:** how many requests a day the provider allows. Athena holds the agent
  back as it gets near, and the **Usage** page shows how many were used, under the endpoint's name
  (when two endpoints share one, the second line says which host each is). Also in **Settings ▸ Budget
  and limits ▸ Daily request limits**. It says nothing about a model's context window: changing it
  leaves the window the context meter shows as it was.

## To choose a model

- **For one thread:** the model button in the message box's footer. The list starts with your
  **Favourites** (the star on a model's row adds or removes it) and the **Recent** picks, then
  the other models under their provider's name, in your endpoints' order. A favourite or recent
  one says its provider at the right. A star moves the model the next time you open the list. A model shows the
  readable name its endpoint gives, when it gives one; point at it for the full name, which
  **Search models...** also finds. The list opens on the thread's model. Search, move with the
  arrow keys, pick a model with `Enter` or a click (the
  list stays open) and then a **Reasoning effort** for models that think (picking one closes it). `Esc` or a click outside
  closes it too. A thread keeps its model until you pick another. On a new
  thread, the model you pick also becomes the default for new threads.
- **For new threads:** **Settings ▸ Models ▸ Default model**.
- The same list, with the same favourites, picks a subagent's model and the models in
  **Settings**.
- `/model` in the message box opens the same picker.

The model list is read from your endpoints once when Athena starts and kept, so the picker opens
at once. It is read again in the background every ten minutes, and at once when you save, remove
or make default an endpoint. A model you just pulled or loaded therefore shows within ten minutes,
or at once if you press **Save changes** on its endpoint. If an endpoint does not answer, the
picker lists only the models configured for that endpoint until the next read.

## Images and vision

Whether a picture you attach reaches the model as a picture depends on the model.

- **Settings ▸ General ▸ Images** decides for every model: **When the model sees images** (the
  default), **Always as images**, or **Never (a file path)** (the agent is given the file's path
  and can look at it with its vision tool).
- **Settings ▸ Models ▸ Image input** lists models with their own setting. Each has **Auto** (go by
  what its endpoint says), **Yes** or **No**, and a badge saying what happens ("Sends images" or
  "Sends file paths"). Local servers often do not say that a model sees pictures: choose the model
  in **Another model takes images** to tell Athena it does. This only counts while **General ▸
  Images** is on its default.

## The context ring

From 70% of the window on, a small ring stands left of the model's name in the message box (in the
warning colour from 90%). Its tooltip has the numbers, the last request's prompt against the
window; click it for **Compact now**, which does what `/compact` does (after a running reply).

## Context window per model

The context window is how many tokens a model can read at once. Athena uses it to know when to
summarise a long thread (compression), how full the context meter in the message box is, and how
large a tool result may be. It normally comes from the server: Ollama, LM Studio, llama.cpp and
OpenRouter say it, and for well-known models Athena has a built-in value. Some servers say a wrong
one (a model loaded with a smaller window than its maximum) or none.

**Settings ▸ Models ▸ Context window** lists the default model and every model you gave a window
of its own. Each row has a number field:

- **Empty** is **Auto**: the field's grey text shows what Auto gives ("Auto (131,072)"), which is
  the endpoint's own **Context window** if you set one, else what the server says. Plain "Auto"
  means the server has not said yet; Athena then assumes 128,000 tokens for compression.
- **A number** (from 1,024 to 10,000,000; you may type it as `131,072`) is used for that model
  over everything else. The row gets a **Custom** badge.
- To set a window for a model that has no row, choose it in **Another model**: a row appears to
  type into. Nothing is saved until you type a number and press Enter (or leave the field).
- To go back to Auto, empty the field and press Enter. A model's row then goes away (the default
  model's stays).

A change applies from the next message you send; a reply already being written keeps the window it
started with. The order Athena goes by is: the model's own window, then the endpoint's **Context
window**, then what the server says (or the built-in value), then 128,000.

### In `config.json`

The same setting can be written by hand in `config.json` in the data folder (close Athena first; it
rewrites the file). Under the endpoint's entry in `providers`, `model_settings` holds one entry per
model id, exactly as the server names the model:

```json
{
  "providers": [
    {
      "id": "ollama",
      "name": "Local Ollama",
      "base_url": "http://localhost:11434/v1",
      "context_length": 32768,
      "model_settings": {
        "qwen3:32b": { "context_length": 40960 },
        "llama3.2:3b": { "context_length": 8192 }
      }
    }
  ],
  "provider": "ollama",
  "model": "qwen3:32b"
}
```

Here `qwen3:32b` gets 40,960 tokens, `llama3.2:3b` 8,192, and every other model of the endpoint
32,768 (the endpoint's `context_length`). `context_window` is accepted as another name for
`context_length` in a model's entry. A value that is not a whole number from 1,024 to 10,000,000
is ignored (Auto), and the rest of the file still loads. Leave `model_settings` out, or a model out
of it, and nothing changes.

If the file itself does not parse (a missing comma, say), Athena reads it as having no endpoints and
refuses to save an endpoint or model setting over it until you fix it; the log says why.

## Summarize a thread now: `/compact`

Athena summarizes a long thread on its own when it nears the context window. To do it yourself,
pick `/compact` in the message box's `/` menu ("Summarize the conversation so far to free up
context"), optionally type what the summary should keep in full (`/compact the parser changes`),
and press `Enter`. The thread shows "Compacting context", then how many tokens the conversation
takes now, and keeps a line where it happened ("Context compacted: 231k to 40k tokens", see
[Inside a thread](projects-and-threads.md#inside-a-thread)). Meanwhile the thread counts as working: **Stop generating** cancels it, and a message
you send waits behind it. Nothing you see in the thread is removed: older messages are replaced by
their summary only in what the model reads. The summary is written by the **Compression** side job's
model ([below](#side-jobs-and-fallbacks)), else by the thread's own. `/compact` is refused while a
turn runs, and ends with "Nothing to compress yet." when the thread is too short to summarize. It
is not available from Zed or t3code yet.

## Side jobs and fallbacks

**Settings ▸ Models** also has:

- **Side jobs:** the models for **Compression** (summarising a long conversation), **Approvals**
  (judging risky commands in the Auto mode), **Thread titles** and **Background review** (also used by
  **Adapt** in **Settings ▸ Staging**). "Same as the default model" unless you pick another, for
  example a small, cheap one. **Reset all** puts them all back.
- **Fallbacks:** when the default endpoint cannot answer (its daily quota is used up, it is down,
  or it lacks the model), the request moves to the next fallback, in order. Note that each fallback
  receives your conversation when that happens.
