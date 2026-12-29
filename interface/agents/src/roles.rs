//! JARVIS's seven specialists and the helpers they may take
//! (`core/agents/specialists.ts`). Only the seven stay; a helper is there for
//! one task. `tools` is the most that kind of agent may ever use: it gets what
//! the one it helps has of these, and each call still goes through the guard.

use serde::Serialize;

use crate::scope::Scope;

pub const RESEARCH: &str = "research_agent";
pub const BROWSER: &str = "browser_agent";
pub const PC: &str = "pc_agent";
pub const CODING: &str = "coding_agent";
pub const DATA: &str = "data_agent";
pub const CHECKING: &str = "qa_agent";
pub const MEMORY: &str = "memory_agent";

pub const GITHUB: &str = "github_research_agent";
pub const WEB: &str = "web_research_agent";
pub const FIT: &str = "architecture_research_agent";
pub const DISCOVERY: &str = "repo_discovery_worker";
pub const RANKING: &str = "repo_code_analysis_worker";
pub const DEEP: &str = "project_deep_analysis_worker";
pub const FACT_CHECK: &str = "fact_check_worker";
pub const PAGE: &str = "browser_page_worker";
pub const PC_LOOK: &str = "pc_inspect_worker";
pub const CODE_READING: &str = "code_analysis_worker";
pub const DIAGNOSIS: &str = "system_diagnostics_worker";
pub const EVIDENCE: &str = "evidence_check_worker";
pub const MEMORY_SEARCH: &str = "memory_retrieval_worker";
pub const MEMORY_CHECK: &str = "memory_consistency_worker";
pub const DATA_PART: &str = "data_analysis_worker";
pub const TEST_RUN: &str = "test_runner_worker";

/// What it does with a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Research,
    Github,
    Web,
    Fit,
    Discovery,
    Ranking,
    Deep,
    FactCheck,
    Browser,
    Page,
    Pc,
    PcLook,
    Coding,
    CodeReading,
    Diagnosis,
    Data,
    DataPart,
    Checking,
    Evidence,
    TestRun,
    Memory,
    MemorySearch,
    MemoryCheck,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub role: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub capabilities: &'static [&'static str],
    pub supported_task_types: &'static [&'static str],
    pub tools: &'static [&'static str],
    pub max_risk: u8,
    pub allowed_child_roles: &'static [&'static str],
    pub examples: &'static [&'static str],
    /// One of the seven.
    pub permanent: bool,
    #[serde(skip)]
    pub does: Does,
}

impl Role {
    pub fn can_spawn(&self) -> bool {
        !self.allowed_child_roles.is_empty()
    }

    pub fn scope(&self) -> Scope {
        Scope {
            tools: self.tools.iter().map(|tool| (*tool).to_owned()).collect(),
            max_risk: self.max_risk,
            can_spawn: self.can_spawn(),
        }
    }

    /// As it is called aloud.
    pub fn spoken(&self) -> &'static str {
        match self.role {
            RESEARCH => "Research Agent",
            CODING => "Engineering Agent",
            BROWSER => "Browser Agent",
            PC => "Desktop Agent",
            MEMORY => "Memory Agent",
            DATA => "Data Agent",
            CHECKING => "Verification Agent",
            _ => self.name,
        }
    }
}

pub fn role(name: &str) -> Option<&'static Role> {
    HELPERS.iter().chain(&SPECIALISTS).find(|role| role.role == name)
}

pub const SPECIALISTS: [Role; 7] = [
    Role {
        role: RESEARCH,
        name: "Research & Intelligence Agent",
        description: "Researches questions on GitHub and the web, compares sources, checks facts and writes a \
                      sourced answer.",
        capabilities: &[
            "research",
            "web_research",
            "github_research",
            "fact_verification",
            "synthesis",
            "source_comparison",
        ],
        supported_task_types: &["research", "comparison", "fact_check"],
        tools: &[
            "web_search",
            "deep_search",
            "news_search",
            "youtube_trending",
            "github_search",
            "github_repo",
            "search_memory",
            "search_documents",
        ],
        max_risk: 1,
        allowed_child_roles: &[GITHUB, WEB, FIT, FACT_CHECK],
        examples: &[
            "Find the best GitHub projects for giving JARVIS browser awareness",
            "Compare Playwright and Puppeteer for JARVIS",
        ],
        permanent: true,
        does: Does::Research,
    },
    Role {
        role: BROWSER,
        name: "Browser & Web Operations Agent",
        description: "Reads and navigates the Chrome debugging browser: tabs, page text, page structure, screenshots.",
        capabilities: &["browser", "page_reading", "navigation"],
        supported_task_types: &["browse", "read_page"],
        tools: &[
            "browser_state",
            "browser_read_page",
            "browser_page_structure",
            "get_browser_tabs",
            "is_tab_open",
            "browser_navigate",
            "browser_scroll",
            "browser_screenshot",
            "browser_tab:new",
            "browser_tab:switch",
            "control_browser:list",
            "control_browser:focus",
            "control_browser:open_url",
            "youtube_search",
            "youtube_play",
            "site_search",
        ],
        max_risk: 1,
        allowed_child_roles: &[PAGE],
        examples: &["What do my open tabs say about the project deadline?"],
        permanent: true,
        does: Does::Browser,
    },
    Role {
        role: PC,
        name: "Desktop & System Operations Agent",
        description: "Observes and operates Windows: open apps and windows, system state, focusing and opening apps. \
                      Sensitive actions ask for approval.",
        capabilities: &["windows", "apps", "system_state"],
        supported_task_types: &["observe_pc", "operate_pc"],
        tools: &[
            "get_system_info",
            "get_system_state",
            "get_pc_state",
            "get_open_apps",
            "get_active_window",
            "is_app_open",
            "system_overview",
            "windows_overview",
            "ui_elements",
            "get_jarvis_service_status",
            "diagnose_app",
            "open_app",
            "control_app:open",
            "control_app:focus",
            "control_window:focus",
            "control_window:minimize",
            "control_window:maximize",
            "screenshot",
        ],
        max_risk: 2,
        allowed_child_roles: &[PC_LOOK, DIAGNOSIS],
        examples: &[
            "Which apps are open and which one is using the most memory?",
            "Why is my local server not working?",
        ],
        permanent: true,
        does: Does::Pc,
    },
    Role {
        role: CODING,
        name: "Software Engineering & Code Execution Agent",
        description: "Reads, explains, tests and (with approval) changes code; git and GitHub: branches, commits, \
                      pushes, GitHub research. Writing, committing and pushing ask for approval.",
        capabilities: &[
            "coding",
            "code_reading",
            "code_analysis",
            "testing",
            "git",
            "github",
            "github_research",
        ],
        supported_task_types: &[
            "explain_code",
            "code_review",
            "edit_code",
            "run_tests",
            "git",
            "github_research",
        ],
        tools: &[
            "read_file",
            "files:list",
            "files:search",
            "files:compare",
            "explain_code",
            "dev_status",
            "dev:scripts",
            "dev:servers",
            "dev:run",
            "git:status",
            "git:diff",
            "git:log",
            "git:branches",
            "git:commit",
            "git:switch",
            "git_overview",
            "git_push",
            "github_search",
            "github_repo",
            "write_file",
            "diagnose_app",
        ],
        max_risk: 3,
        allowed_child_roles: &[CODE_READING, TEST_RUN, DISCOVERY, RANKING],
        examples: &[
            "Explain what core/orchestrator.ts does",
            "Find TypeScript libraries for Chrome DevTools Protocol",
            "What changed in git recently?",
        ],
        permanent: true,
        does: Does::Coding,
    },
    Role {
        role: DATA,
        name: "Data & Problem-Solving Agent",
        description: "Exact calculations, statistics, comparisons and log analysis; splits independent analyses \
                      across workers and combines them.",
        capabilities: &["data_analysis", "calculation", "comparison", "log_analysis"],
        supported_task_types: &["calculate", "analyze_data", "compare", "analyze_logs"],
        tools: &["data_tools", "read_file", "files:search"],
        max_risk: 0,
        allowed_child_roles: &[DATA_PART],
        examples: &[
            "What is the average of 12, 15, 19 and 30?",
            "Summarise the errors in this log",
        ],
        permanent: true,
        does: Does::Data,
    },
    Role {
        role: CHECKING,
        name: "Verification, Security & Reliability Agent",
        description: "Checks results, evidence and code changes separately: runs checks and tests, reviews diffs, \
                      reports defects. It cannot approve actions or change anything.",
        capabilities: &["verification", "testing", "qa", "diagnosis", "security_review"],
        supported_task_types: &["verify", "run_tests", "diagnose", "review"],
        tools: &[
            "dev_status",
            "dev:scripts",
            "dev:run",
            "read_file",
            "files:search",
            "git:status",
            "git:diff",
            "diagnose_app",
            "github_repo",
            "web_search",
        ],
        max_risk: 1,
        allowed_child_roles: &[TEST_RUN, EVIDENCE],
        examples: &[
            "Run the type check and tell me what fails",
            "Check the sources behind this research result",
        ],
        permanent: true,
        does: Does::Checking,
    },
    Role {
        role: MEMORY,
        name: "Memory & Personalization Agent",
        description: "Searches JARVIS's memory and documents, and stores what the user asks to keep after checking it \
                      is not already known.",
        capabilities: &["memory", "knowledge", "personalization"],
        supported_task_types: &["recall", "remember"],
        tools: &["search_memory", "search_documents", "save_relation", "ingest_documents"],
        max_risk: 1,
        allowed_child_roles: &[MEMORY_SEARCH, MEMORY_CHECK],
        examples: &[
            "What do you remember about my Python project?",
            "Remember that my exam is on Friday",
        ],
        permanent: true,
        does: Does::Memory,
    },
];

const fn helper(
    role: &'static str,
    name: &'static str,
    capabilities: &'static [&'static str],
    tools: &'static [&'static str],
    max_risk: u8,
    does: Does,
) -> Role {
    Role {
        role,
        name,
        description: "",
        capabilities,
        supported_task_types: &[],
        tools,
        max_risk,
        allowed_child_roles: &[],
        examples: &[],
        permanent: false,
        does,
    }
}

const HELPERS: [Role; 16] = [
    Role {
        description: "Finds and ranks GitHub projects for a question.",
        allowed_child_roles: &[DISCOVERY, RANKING],
        ..helper(
            GITHUB,
            "GitHub Research Agent",
            &["github_research", "code_analysis"],
            &["github_search", "github_repo"],
            1,
            Does::Github,
        )
    },
    Role {
        description: "Searches the web for articles, docs and comparisons.",
        ..helper(
            WEB,
            "Web Research Agent",
            &["web_research"],
            &["web_search", "deep_search"],
            1,
            Does::Web,
        )
    },
    Role {
        description: "Judges how each candidate fits JARVIS, as candidates are found.",
        ..helper(
            FIT,
            "Architecture Research Agent",
            &["architecture_review"],
            &[],
            0,
            Does::Fit,
        )
    },
    Role {
        description: "Searches GitHub for candidate repositories.",
        ..helper(
            DISCOVERY,
            "Repository Discovery Worker",
            &["github_search"],
            &["github_search"],
            1,
            Does::Discovery,
        )
    },
    Role {
        description: "Ranks discovered repositories and sends the leading one for a deep look.",
        // It has `github_repo` only to hand it on: a helper's tools come from the one it helps.
        allowed_child_roles: &[DEEP],
        ..helper(
            RANKING,
            "Repository Code Analysis Worker",
            &["code_analysis", "ranking"],
            &["github_repo"],
            1,
            Does::Ranking,
        )
    },
    Role {
        description: "Reads one repository's README, files and licence.",
        ..helper(
            DEEP,
            "Project Deep Analysis Worker",
            &["repo_reading", "code_analysis"],
            &["github_repo"],
            1,
            Does::Deep,
        )
    },
    Role {
        description: "Checks a disputed claim at its most reliable source.",
        ..helper(
            FACT_CHECK,
            "Fact Check Worker",
            &["fact_verification"],
            &["github_repo", "web_search"],
            1,
            Does::FactCheck,
        )
    },
    Role {
        description: "Reads one page or tab.",
        ..helper(
            PAGE,
            "Browser Page Worker",
            &["page_reading"],
            &["browser_state", "browser_read_page", "browser_page_structure"],
            0,
            Does::Page,
        )
    },
    Role {
        description: "Looks at one part of the PC's state.",
        ..helper(
            PC_LOOK,
            "PC Inspection Worker",
            &["system_state"],
            &[
                "get_system_info",
                "get_open_apps",
                "get_active_window",
                "system_overview",
                "windows_overview",
            ],
            0,
            Does::PcLook,
        )
    },
    Role {
        description: "Reads and explains one part of the code.",
        ..helper(
            CODE_READING,
            "Code Analysis Worker",
            &["code_reading"],
            &["read_file", "files:list", "files:search", "explain_code"],
            0,
            Does::CodeReading,
        )
    },
    Role {
        description: "Finds why one app, server or part of the PC is not working; proposes repairs, runs none.",
        ..helper(
            DIAGNOSIS,
            "System Diagnostics Worker",
            &["diagnosis", "system_state"],
            &[
                "diagnose_app",
                "system_overview",
                "get_system_info",
                "get_jarvis_service_status",
            ],
            0,
            Does::Diagnosis,
        )
    },
    Role {
        description: "Re-reads one cited source and compares it with the answer.",
        ..helper(
            EVIDENCE,
            "Evidence Check Worker",
            &["fact_verification"],
            &["github_repo"],
            1,
            Does::Evidence,
        )
    },
    Role {
        description: "Searches memory or documents for one thing.",
        ..helper(
            MEMORY_SEARCH,
            "Memory Retrieval Worker",
            &["memory"],
            &["search_memory", "search_documents"],
            0,
            Does::MemorySearch,
        )
    },
    Role {
        description: "Checks a new fact against memory: ADD, UPDATE or NONE. Never writes.",
        ..helper(
            MEMORY_CHECK,
            "Memory Consistency Worker",
            &["memory"],
            &["search_memory"],
            0,
            Does::MemoryCheck,
        )
    },
    Role {
        description: "Does one calculation or analysis.",
        ..helper(
            DATA_PART,
            "Data Analysis Worker",
            &["calculation", "data_analysis"],
            &["data_tools"],
            0,
            Does::DataPart,
        )
    },
    Role {
        description: "Runs one check or test script.",
        ..helper(
            TEST_RUN,
            "Test Runner Worker",
            &["testing"],
            &["dev_status", "dev:run"],
            1,
            Does::TestRun,
        )
    },
];
