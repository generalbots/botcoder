# Add file attachments and image input

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 01, provider work

## Problem

The agent is text-only. Screenshots, diagrams and PDFs cannot be given to the
model, and there is no way to attach a file to a message without pasting it.

## Goal

Support attaching text files and images to a user message, serialise them for
each provider correctly, and show attachments in the TUI.

## Data model

Extend `Message` with:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub path: String,        // display path
    pub mime: String,
    pub base64: String,      // raw bytes, base64-encoded (images only)
    pub text: Option<String>, // extracted text for text-like files
}
```

- `Message.attachments: Vec<Attachment>` with `#[serde(default)]`.
- Text-like files (`text/*`, `application/json`, `application/pdf` is **not**
  text-like) are read as UTF-8 and stored in `text`.
- Images: `image/png`, `image/jpeg`, `image/webp`, `image/gif`.
- Per-file cap: 10 MiB; per-message cap: 4 attachments.
- Base64: implement with a small encoder in `src/base64.rs` or add one dependency;
  do not hand-roll decoding.

## Commands

- `/attach <path>` reads the file, validates type and size, and adds it to the
  next user message. Multiple attachments allowed.
- `/attachments` lists pending attachments; `/detach <index>` removes one.
- Input pane shows chips: `[img screenshot.png] [file notes.md]`.
- Submitting a message clears pending attachments after they are copied into it.

## Provider serialisation

Chat Completions:

```json
{"role":"user","content":[
  {"type":"text","text":"..."},
  {"type":"image_url","image_url":{"url":"data:image/png;base64,..."}}
]}
```

Messages API:

```json
{"role":"user","content":[
  {"type":"text","text":"..."},
  {"type":"image","source":{"type":"base64","media_type":"image/png","data":"..."}}
]}
```

Text-file attachments are appended to the text part as:

```
<file path="notes.md">
...contents...
</file>
```

If a model declares no image capability in the provider catalog, sending an image
must fail with a clear error before the request, not after.

## Files to create / change

- `src/llm/mod.rs`: `Attachment`, message field.
- `src/llm/openai.rs` and `src/llm/anthropic.rs`: content-part serialisation.
- `src/attach.rs`: read/validate/encode, MIME detection by extension.
- `src/app.rs`: `/attach`, `/attachments`, `/detach`; clear on submit.
- `src/ui.rs`: attachment chips.
- `src/prompt.rs`: mention that attachments are user-provided context.

## Acceptance criteria

- [ ] `/attach src/main.rs` adds a text attachment and the model receives its content.
- [ ] `/attach shot.png` produces a valid data URL for Chat Completions.
- [ ] The Messages API payload uses the `image` + `base64` source shape.
- [ ] More than 10 MiB is rejected with a clear message.
- [ ] More than 4 attachments is rejected.
- [ ] Attachments are not persisted into session files as base64 by default;
      store the path and mime only, and mark them `unloaded` on resume.
- [ ] Pure serialisation functions are unit tested.

## Tests

- `attach::tests::detects_mime_by_extension`
- `attach::tests::rejects_oversize`
- `attach::tests::text_file_is_embedded`
- `llm::tests::openai_serialises_image_part`
- `llm::tests::anthropic_serialises_image_part`
- `llm::tests::text_attachment_appended_to_text`

## Out of scope

- PDF text extraction.
- Camera capture.
- Audio and video.
