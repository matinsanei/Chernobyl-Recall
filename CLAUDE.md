# CLAUDE.md — Project Instructions for Chernobyl: Recall

> Read and strictly follow [`AGENTS.md`](AGENTS.md) in full before writing code or opening PRs.

## Key Mandates
1. **Zero-Hallucination Policy:** Never invent S.T.A.L.K.E.R. 2 or UE 5.5.4 symbols; tag unverified game symbols with `// TODO: [REQUIRES_DUMPER7_SDK_LOOKUP]`.
2. **Ideas Notebook:** Check [`Docs/IDEAS.md`](Docs/IDEAS.md) when planning milestones or community-hosting features.
3. **Always Use CodeRabbit for PR Reviews:**
   - Every Pull Request **MUST** be reviewed with **CodeRabbit** (`@coderabbitai review`). It is free and provides thorough automated reviews across Rust, C++20, and JS.
   - Post `@coderabbitai review` if not auto-triggered, resolve any valid review feedback, and ensure all CI checks are green before merging.
4. **Zero-Touch Game Directory Policy (Non-Negotiable):**
   - **NEVER** modify, patch, overwrite, or even copy files into the S.T.A.L.K.E.R. 2 game installation directory. Keep all mod binaries, configs, and assets isolated outside the game folder (runtime injection / external staging).
   - Accessing or writing inside the game directory is **strictly forbidden**, except in truly critical situations **AND** with explicit prior permission from the user.
