//! What a repair may write to (`core/worktreeExecutor.ts`).

use jarvis_base::hits;

/// Files that only the owner changes: those on
/// `ai_workflows/_config/RUNTIME_PROTECTED_FILES.md`, and the list itself. One
/// that ends in "/" stands for everything in it.
pub const PROTECTED: &[&str] = &[
    "ai_workflows/_config/RUNTIME_PROTECTED_FILES.md",
    "jarvis.ts",
    "bridge/nodeBridge.ts",
    "bridge/modelRouter.ts",
    "bridge/groqProvider.ts",
    "bridge/anthropicProvider.ts",
    "bridge/modelCategories.ts",
    "bridge/providerGuard.ts",
    "bridge/usageLedger.ts",
    "bridge/llmStatus.ts",
    "core/orchestrator.ts",
    "core/deterministicRoutes.ts",
    "core/agentStateMachine.ts",
    "core/toolRegistryV2.ts",
    "core/toolCatalog.ts",
    "core/skillLoader.ts",
    "core/taskGraphEngine.ts",
    "core/conversationBus.ts",
    "skills/automation/skill.ts",
    "voice/wakeWords.py",
    "voice/stt.py",
    "voice/tts.py",
    "memory/memoryManager.ts",
    "memory/redisCache.ts",
    "memory/vectorMemorySupervisor.ts",
    "memory/vectorMemory.py",
    "memory/unifiedContextBuilder.ts",
    "memory/graphMemory.ts",
    "core/toolExecutionSandbox.ts",
    "core/commandSafety.ts",
    "core/issueStore.ts",
    "core/repairRun.ts",
    "core/codeRepair.ts",
    "core/worktreeExecutor.ts",
    "self_healing/repairExecutor.ts",
    "self_healing/recoveryPlanner.ts",
    "self_healing/selfHealingManager.ts",
    "core/agents/",
    "memory/secondBrain.ts",
    "memory/vault.ts",
    "core/obsidianMirror.ts",
    "control/pcControlKernel.ts",
    "tests/nodeBridgeSingletonTest.ts",
    "tests/voiceRouteMockTest.ts",
    "tests/interruptGatingTest.ts",
    "tests/openAppSmokeTest.ts",
    "tests/latencySmokeTest.ts",
    "tests/deterministicCommandRouteTest.ts",
];

/// The Rust parts that do what those files do. The owner's rule holds for them
/// too, until the owner says otherwise.
pub const PROTECTED_RUST: &[&str] = &[
    "interface/guard/",
    "interface/repair/",
    "interface/core/",
    "interface/models/",
    "interface/tools/",
    "interface/agents/",
    "interface/memory/",
    "interface/pc/",
    "interface/voice/",
    "interface/brain/",
    "interface/health/src/problems.rs",
    "interface/health/src/heal.rs",
    "interface/health/src/mirror.rs",
    "interface/hands/src/all.rs",
    "interface/hands/src/command.rs",
    "interface/hands/src/run.rs",
    "interface/hands/src/steer/",
    "interface/base/src/secrets.rs",
    "interface/base/src/child.rs",
    "interface/base/src/paths.rs",
];

fn is_on(list: &[&str], file: &str) -> bool {
    let file = file.to_lowercase();
    list.iter().any(|known| {
        let known = known.to_lowercase();
        if known.ends_with('/') {
            file.starts_with(&known)
        } else {
            file == known
        }
    })
}

fn is_never(file: &str) -> bool {
    hits!(
        r"^security/|(?:^|/)\.env(?:\.|$)|(?:^|/)package(?:-lock)?\.json$|(?:^|/)pnpm-lock\.yaml$|(?:^|/)yarn\.lock$|(?:^|/)requirements[^/]*\.txt$|^data/|(?:^|/)\.git(?:/|$)|(?:^|/)node_modules(?:/|$)|^\.github/",
        file
    )
}

/// What a Rust program is built from and how: a change here can run anything.
fn is_how_rust_is_built(file: &str) -> bool {
    hits!(
        r"(?:^|/)(?:cargo\.(?:toml|lock)|build\.rs|rust-toolchain(?:\.toml)?|\.?(?:clippy|rustfmt|deny)\.toml|\.cargo(?:/.*)?)$",
        "i",
        file
    )
}

/// The path without "./" parts, with "/" between its names.
pub fn plain(path: &str) -> String {
    let path = path.replace('\\', "/");
    let names: Vec<&str> = path.split('/').filter(|name| *name != ".").collect();
    names.join("/")
}

/// Why a repair may not write to this path. `None`: it may.
pub fn problem(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    if p.is_empty() || p.starts_with('/') || hits!("^[A-Za-z]:", &p) {
        let shown = if p.is_empty() { "(empty)" } else { &p };
        return Some(format!("{shown} is not a repository-relative path"));
    }
    if p.split('/').any(|name| name == ".." || name.is_empty()) {
        return Some(format!("{p} leaves the repository"));
    }
    // Windows has several names for one file: a dot or a space at the end falls
    // away, "name:stream" is the same file, "NAME~1.TS" is its short name.
    let is_odd = |name: &str| name.ends_with(['.', ' ']) || name.contains(':') || hits!(r"~\d", name);
    if p.split('/').any(|name| name != "." && is_odd(name)) {
        return Some(format!(
            "{p} is not a plain repository path (a trailing dot or space, a \":\" or a short \"~1\" name)"
        ));
    }
    // Neither "./" nor capital letters hide a file: it is one file on Windows.
    let file = plain(&p);
    if is_never(&file) || is_never(&file.to_lowercase()) || is_how_rust_is_built(&file) {
        return Some(format!(
            "{p} is a path no repair may change (security policy, secrets, dependencies, data, git or CI)"
        ));
    }
    if is_on(PROTECTED, &file) {
        return Some(format!(
            "{p} is a protected runtime file (ai_workflows/_config/RUNTIME_PROTECTED_FILES.md); no repair may change it, only the owner with approval"
        ));
    }
    if is_on(PROTECTED_RUST, &file) {
        return Some(format!(
            "{p} does in Rust what a protected runtime file does; no repair may change it, only the owner with approval"
        ));
    }
    if file.to_lowercase().starts_with("tests/recordings/") {
        return Some(format!(
            "{p} is what the Rust parts are held against; no repair may change it"
        ));
    }
    None
}
