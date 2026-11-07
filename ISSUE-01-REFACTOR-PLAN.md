# Issue: Comprehensive CLI Refactor - Modern Multipane TUI & Multi-Model Support

## Overview
The goal of this refactor is to evolve the current linear CLI into a modern, fixed-box terminal application (TUI) with a multipane layout, without losing the original "botcoder" identity. We will leverage `ratatui` and `crossterm` (already present in the dependencies) to build this robust interface. Furthermore, the architecture must be updated to seamlessly support upcoming, cutting-edge AI models (e.g., Claude 4.8, GLM 5.1, Minimax M3).

## Key Objectives

### 1. Fixed-Box, Multipane TUI
- **Layout:** Transition from standard output printing to a structured `ratatui` interface.
  - **Main Chat Pane:** Displays the conversation history (Assistant and User).
  - **Context/Workspace Pane:** Shows currently active files, project root, and active context.
  - **Status/Metrics Pane:** Real-time token usage (TPM limiter metrics), current active model, and operational status.
  - **Input Box:** A fixed, persistent input field at the bottom for instructions and commands.
- **Aesthetics (The "Vibe"):** Maintain the edgy, futuristic aesthetic of the original botcoder but with modern responsiveness and clean borders.

### 2. Command System
- Implement a command parser for the input box to handle user directives.
  - `/model <name>`: Switch the active LLM provider on the fly.
  - `/add <path>`: Add specific files to the context.
  - `/clear`: Wipe the current conversation history.
  - `/quit` or `ESC`: Gracefully exit the TUI.

### 3. Multi-Model Provider Abstraction
- **Current State:** Hardcoded to `AzureOpenAIClient`.
- **Future State:** Introduce a robust `LLMProvider` trait implementation that allows hot-swapping models.
  - Support for Anthropic models (preparing for 4.8+).
  - Support for Zhipu (GLM 5.1).
  - Support for Minimax (M3).
- **Tool Calling:** Transition from the manual Regex-based delta parsing to native structured Tool Calling (JSON/Functions) which is supported by all modern multi-modal LLMs. This will dramatically increase the reliability of file modifications and command execution.

### 4. Code Architecture Improvements
- **Event Loop:** Implement an async event loop (using `tokio`) that listens for both terminal events (`crossterm` keystrokes) and backend LLM streams concurrently.
- **State Management:** Decouple the TUI rendering state from the LLM execution logic. The TUI should simply render the current application state (App struct).

## Implementation Phases
1. **Phase 1: TUI Skeleton** - Initialize `ratatui`, setup the multipane layout, and mock the data. Route keyboard events to the input box.
2. **Phase 2: LLM Trait Abstraction** - Refactor `llm.rs` to support multiple clients based on `.env` or runtime commands.
3. **Phase 3: Integration & Event Loop** - Connect the TUI state to the `TPMLimiter` and LLM execution loop. Handle streaming responses to update the Chat Pane in real-time.
4. **Phase 4: Tool Calling Upgrade** - Standardize the `extract_tools` logic to rely on native LLM function calling formats rather than manual string matching.

## Notes
- Do not mention other specific open-source CLI tools by name in the codebase; the focus is on standardizing our own unique botcoder experience.
- The TPM Limiter logic is already robust and should simply be visually integrated into the new UI metrics pane.
