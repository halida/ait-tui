use std::collections::{HashMap, HashSet};

use crate::client::LOCAL_HOST_ID;
use crate::client::protocol::{AgentSnapshot, Workspace};
use crate::state::StatusBucket;

/// Methods the task board may call; `agent.attention.clear.request` is new
/// and advertised in the hello capability list.
pub const AGENT_ATTENTION_CLEAR_METHOD: &str = "agent.attention.clear.request";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskLane {
    NeedsAction,
    Running,
    Review,
    Done,
}

pub const TASK_LANES: [TaskLane; 4] = [
    TaskLane::NeedsAction,
    TaskLane::Running,
    TaskLane::Review,
    TaskLane::Done,
];

impl TaskLane {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsAction => "Needs action",
            Self::Running => "Running",
            Self::Review => "Review",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskSort {
    #[default]
    Recent,
    Oldest,
}

impl TaskSort {
    pub fn toggle(self) -> Self {
        match self {
            Self::Recent => Self::Oldest,
            Self::Oldest => Self::Recent,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "最近活动",
            Self::Oldest => "最早活动",
        }
    }
}

/// A task board card: mirrors ait's `BoardTask` (agent, host/project/workspace
/// metadata, own bucket and subtree-aggregated bucket/activity/children).
#[derive(Debug, Clone)]
pub struct BoardTask {
    pub key: String,
    pub agent: AgentSnapshot,
    pub host_id: String,
    pub host_label: String,
    pub project_key: String,
    pub project_name: String,
    pub workspace_name: String,
    pub parent_key: Option<String>,
    pub own_bucket: StatusBucket,
    /// Most urgent bucket in this subtree (needs_input > failed > attention > running > done).
    pub bucket: StatusBucket,
    pub activity_at: String,
    pub children: Vec<BoardTask>,
}

impl BoardTask {
    pub fn title(&self) -> String {
        self.agent.display_title()
    }

}

#[derive(Debug, Clone, Default)]
pub struct TaskBoardModel {
    pub roots: Vec<BoardTask>,
}

impl TaskBoardModel {
    pub fn find(&self, key: &str) -> Option<&BoardTask> {
        fn find_in<'a>(task: &'a BoardTask, key: &str) -> Option<&'a BoardTask> {
            if task.key == key {
                return Some(task);
            }
            task.children
                .iter()
                .find_map(|child| find_in(child, key))
        }
        self.roots.iter().find_map(|root| find_in(root, key))
    }

    pub fn len(&self) -> usize {
        fn count(task: &BoardTask) -> usize {
            1 + task.children.iter().map(count).sum::<usize>()
        }
        self.roots.iter().map(count).sum()
    }
}

pub fn task_key(host_id: &str, agent_id: &str) -> String {
    format!("{host_id}\u{1f}{agent_id}")
}

pub fn path_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

pub fn task_lane(bucket: StatusBucket) -> TaskLane {
    match bucket {
        StatusBucket::NeedsInput => TaskLane::NeedsAction,
        StatusBucket::Running => TaskLane::Running,
        StatusBucket::Attention | StatusBucket::Failed => TaskLane::Review,
        StatusBucket::Done => TaskLane::Done,
    }
}

pub fn lane_priority(bucket: StatusBucket) -> usize {
    StatusBucket::ORDER
        .iter()
        .position(|item| *item == bucket)
        .unwrap_or(StatusBucket::ORDER.len())
}

fn turn_phase_open(agent: &AgentSnapshot) -> bool {
    agent.active_turn.is_some()
}

/// Own bucket semantics matching ait `boardTask` derivation, adapted to the
/// fields `AgentSnapshot` already carries.
pub fn task_own_bucket(agent: &AgentSnapshot) -> StatusBucket {
    if agent.has_pending_permission() || agent.status == "needs_input" {
        return StatusBucket::NeedsInput;
    }
    if matches!(agent.status.as_str(), "error" | "failed")
        || agent.attention_reason.as_deref() == Some("error")
    {
        return StatusBucket::Failed;
    }
    let running_by_turn = turn_phase_open(agent) && agent.status != "error";
    if matches!(agent.status.as_str(), "running" | "initializing") || running_by_turn {
        return StatusBucket::Running;
    }
    if agent.requires_attention || agent.status == "attention" {
        return StatusBucket::Attention;
    }
    StatusBucket::Done
}

/// True when a running/initializing agent is still in an active turn.
pub fn task_agent_active(agent: &AgentSnapshot) -> bool {
    matches!(agent.status.as_str(), "running" | "initializing") || turn_phase_open(agent)
}

/// Matches the TUI quick-reply notion of "waiting for the user": finished turn,
/// no pending permission, and not running/error/closed.
pub fn task_awaiting_confirmation(agent: &AgentSnapshot) -> bool {
    !agent.has_pending_permission()
        && !matches!(
            agent.status.as_str(),
            "running" | "initializing" | "error" | "failed" | "closed"
        )
}

pub fn task_descendants(task: &BoardTask) -> Vec<&BoardTask> {
    let mut out = Vec::new();
    fn collect<'a>(task: &'a BoardTask, out: &mut Vec<&'a BoardTask>) {
        for child in &task.children {
            out.push(child);
            collect(child, out);
        }
    }
    collect(task, &mut out);
    out
}

fn task_family(task: &BoardTask) -> Vec<&BoardTask> {
    let mut family = vec![task];
    family.extend(task_descendants(task));
    family
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskActions {
    pub stop: bool,
    pub read: bool,
    pub archive: bool,
}

pub fn task_actions(task: &BoardTask) -> TaskActions {
    let active = task_family(task).iter().any(|member| {
        matches!(
            member.own_bucket,
            StatusBucket::Running | StatusBucket::NeedsInput
        )
    });
    TaskActions {
        stop: task_agent_active(&task.agent),
        read: task.own_bucket == StatusBucket::Attention && task.agent.requires_attention,
        archive: !active && !task.agent.is_archived(),
    }
}

#[derive(Debug, Clone, Default)]
pub struct TaskFilters {
    pub host_id: Option<String>,
    pub project_key: Option<String>,
    pub search: String,
    pub sort: TaskSort,
}

/// Build the board from the already loaded local/remote agent directory.
/// Archived agents are excluded; child tasks are grouped under their parent
/// (same host first, then a unique cross-host id). Cyclic ancestry stays
/// visible as roots so no task is lost.
pub fn build_task_board(
    agents: &[AgentSnapshot],
    workspaces: &[Workspace],
    host_label: &dyn Fn(&str) -> String,
) -> TaskBoardModel {
    let workspace_by_key: HashMap<(&str, &str), &Workspace> = workspaces
        .iter()
        .map(|workspace| {
            (
                (
                    effective_host(workspace.host_id.as_str()),
                    workspace.id.as_str(),
                ),
                workspace,
            )
        })
        .collect();

    struct Draft {
        task: BoardTask,
    }

    let mut drafts: Vec<Draft> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
    for agent in agents {
        if agent.is_archived() {
            continue;
        }
        let host_id = effective_host(agent.host_id.as_str()).to_owned();
        let workspace = agent
            .workspace_id
            .as_deref()
            .and_then(|id| workspace_by_key.get(&(host_id.as_str(), id)).copied());
        let project_name = workspace
            .and_then(|workspace| {
                workspace
                    .project_custom_name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                    .or_else(|| {
                        let name = workspace.project_display_name.as_str();
                        (!name.trim().is_empty()).then_some(name)
                    })
                    .or_else(|| {
                        let name = workspace.project_id.as_str();
                        (!name.trim().is_empty()).then_some(name)
                    })
            })
            .map(str::to_owned)
            .unwrap_or_else(|| path_name(&agent.cwd));
        let project_id = workspace
            .and_then(|workspace| {
                let project_id = workspace.project_id.trim();
                (!project_id.is_empty()).then_some(project_id)
            })
            .map(str::to_owned)
            .unwrap_or_else(|| project_name.clone());
        let workspace_name = workspace
            .map(|workspace| workspace.display_name().trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| path_name(&agent.cwd));
        let own_bucket = task_own_bucket(agent);
        let key = task_key(&host_id, &agent.id);
        let activity_at = agent.updated_at.clone().unwrap_or_default();
        let idx = drafts.len();
        by_key.insert(key.clone(), idx);
        by_id.entry(agent.id.clone()).or_default().push(idx);
        drafts.push(Draft {
            task: BoardTask {
                key,
                agent: agent.clone(),
                host_label: host_label(&host_id),
                host_id,
                project_key: task_key(
                    effective_host(agent.host_id.as_str()),
                    &format!("project:{project_id}"),
                ),
                project_name,
                workspace_name,
                parent_key: None,
                own_bucket,
                bucket: own_bucket,
                activity_at,
                children: Vec::new(),
            },
        });
    }

    let mut parent_indices: Vec<Option<usize>> = vec![None; drafts.len()];
    for (idx, draft) in drafts.iter().enumerate() {
        let Some(parent_id) = draft.task.agent.parent_agent_id.as_deref() else {
            continue;
        };
        let host_id = draft.task.host_id.as_str();
        let same_host = by_key.get(&task_key(host_id, parent_id)).copied();
        let cross_host = by_id
            .get(parent_id)
            .filter(|matches| matches.len() == 1)
            .map(|matches| matches[0]);
        let parent = same_host.or(cross_host);
        if let Some(parent) = parent
            && parent != idx
        {
            parent_indices[idx] = Some(parent);
        }
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); drafts.len()];
    let mut root_indices = Vec::new();
    for idx in 0..drafts.len() {
        let Some(parent) = parent_indices[idx] else {
            root_indices.push(idx);
            continue;
        };
        // Corrupt/cyclic ancestry must not hide a task or recurse forever.
        let mut ancestor = Some(parent);
        let mut visited = HashSet::new();
        visited.insert(idx);
        while let Some(current) = ancestor {
            if !visited.insert(current) {
                break;
            }
            ancestor = parent_indices[current];
        }
        if ancestor.is_some() {
            root_indices.push(idx);
        } else {
            children[parent].push(idx);
        }
    }

    fn build(
        idx: usize,
        drafts: &[Draft],
        children: &[Vec<usize>],
        parent_key: Option<&str>,
    ) -> BoardTask {
        let mut task = drafts[idx].task.clone();
        task.parent_key = parent_key.map(str::to_owned);
        let parent_key = task.key.clone();
        let mut child_indices = children[idx].clone();
        child_indices.sort_by(|&a, &b| {
            let left = &drafts[a].task;
            let right = &drafts[b].task;
            left.activity_at
                .cmp(&right.activity_at)
                .then_with(|| left.key.cmp(&right.key))
        });
        task.children = child_indices
            .into_iter()
            .map(|child| build(child, drafts, children, Some(&parent_key)))
            .collect();
        for child in &task.children {
            if lane_priority(child.bucket) < lane_priority(task.bucket) {
                task.bucket = child.bucket;
            }
            if child.activity_at > task.activity_at {
                task.activity_at = child.activity_at.clone();
            }
        }
        task
    }

    let mut roots: Vec<BoardTask> = root_indices
        .into_iter()
        .map(|idx| build(idx, &drafts, &children, None))
        .collect();
    roots.sort_by(|a, b| {
        lane_priority(a.bucket)
            .cmp(&lane_priority(b.bucket))
            .then_with(|| b.activity_at.cmp(&a.activity_at))
            .then_with(|| a.key.cmp(&b.key))
    });
    TaskBoardModel { roots }
}

fn effective_host(host_id: &str) -> &str {
    if host_id.is_empty() {
        LOCAL_HOST_ID
    } else {
        host_id
    }
}

/// Filter roots by host/project/search (family-aware) and order by lane,
/// then activity according to `sort`. Matches ait `filterTaskBoard`.
pub fn filter_task_board<'a>(
    roots: &'a [BoardTask],
    filters: &TaskFilters,
) -> Vec<&'a BoardTask> {
    let words: Vec<String> = filters
        .search
        .split_whitespace()
        .map(|word| word.to_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let mut visible: Vec<&BoardTask> = roots
        .iter()
        .filter(|task| {
            let family = task_family(task);
            if let Some(host_id) = filters.host_id.as_deref()
                && !family
                    .iter()
                    .any(|member| effective_host(&member.host_id) == host_id)
            {
                return false;
            }
            if let Some(project_key) = filters.project_key.as_deref()
                && !family
                    .iter()
                    .any(|member| member.project_key == project_key)
            {
                return false;
            }
            if words.is_empty() {
                return true;
            }
            let haystack = family
                .iter()
                .map(|member| {
                    [
                        member.agent.title.as_deref().unwrap_or("").to_owned(),
                        member.agent.provider.clone(),
                        member
                            .agent
                            .model
                            .clone()
                            .unwrap_or_default()
                            .to_owned(),
                        member.project_name.clone(),
                        member.workspace_name.clone(),
                        member.host_label.clone(),
                        member.agent.cwd.clone(),
                    ]
                    .join(" ")
                })
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            words.iter().all(|word| haystack.contains(word))
        })
        .collect();
    visible.sort_by(|a, b| {
        let lane_order =
            TASK_LANES
                .iter()
                .position(|lane| *lane == task_lane(a.bucket))
                .unwrap_or(0)
                .cmp(
                    &TASK_LANES
                        .iter()
                        .position(|lane| *lane == task_lane(b.bucket))
                        .unwrap_or(0),
                );
        if lane_order != std::cmp::Ordering::Equal {
            return lane_order;
        }
        if task_lane(a.bucket) == TaskLane::NeedsAction && a.bucket != b.bucket {
            let priority = lane_priority(a.bucket).cmp(&lane_priority(b.bucket));
            if priority != std::cmp::Ordering::Equal {
                return priority;
            }
        }
        let by_time = match filters.sort {
            TaskSort::Recent => b.activity_at.cmp(&a.activity_at),
            TaskSort::Oldest => a.activity_at.cmp(&b.activity_at),
        };
        by_time.then_with(|| a.key.cmp(&b.key))
    });
    visible
}

#[derive(Debug, Clone)]
pub struct TaskListRow<'a> {
    pub task: &'a BoardTask,
    pub depth: usize,
    pub parent_title: Option<String>,
}

/// Flatten visible roots into list rows, optionally including descendants.
pub fn flatten_visible_rows<'a>(
    roots: &[&'a BoardTask],
    show_children: bool,
) -> Vec<TaskListRow<'a>> {
    fn push<'a>(
        task: &'a BoardTask,
        depth: usize,
        parent_title: Option<String>,
        show_children: bool,
        out: &mut Vec<TaskListRow<'a>>,
    ) {
        out.push(TaskListRow {
            task,
            depth,
            parent_title,
        });
        if !show_children {
            return;
        }
        let title = task.title();
        for child in &task.children {
            push(child, depth + 1, Some(title.clone()), show_children, out);
        }
    }
    let mut rows = Vec::new();
    for root in roots {
        push(root, 0, None, show_children, &mut rows);
    }
    rows
}

/// Project filter options (all projects present under the optional host filter).
pub fn project_options(
    roots: &[BoardTask],
    host_id: Option<&str>,
) -> Vec<(String, String)> {
    fn collect(task: &BoardTask, out: &mut HashMap<String, String>) {
        out.entry(task.project_key.clone())
            .or_insert_with(|| task.project_name.clone());
        for child in &task.children {
            collect(child, out);
        }
    }
    let mut seen = HashMap::new();
    for root in roots {
        if let Some(host_id) = host_id
            && !task_family(root)
                .iter()
                .any(|member| effective_host(&member.host_id) == host_id)
        {
            continue;
        }
        collect(root, &mut seen);
    }
    let mut options: Vec<(String, String)> = seen.into_iter().collect();
    options.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then_with(|| a.0.cmp(&b.0)));
    options
}

/// Count tasks per lane (root cards only, matching ait lane headers).
pub fn lane_counts(roots: &[&BoardTask]) -> [(TaskLane, usize); 4] {
    let mut counts = [
        (TaskLane::NeedsAction, 0),
        (TaskLane::Running, 0),
        (TaskLane::Review, 0),
        (TaskLane::Done, 0),
    ];
    for root in roots {
        let lane = task_lane(root.bucket);
        if let Some((_, count)) = counts.iter_mut().find(|(item, _)| *item == lane) {
            *count += 1;
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(id: &str, title: &str, project_id: &str, project_name: &str, host: &str) -> Workspace {
        Workspace {
            id: id.to_owned(),
            project_id: project_id.to_owned(),
            name: title.to_owned(),
            title: Some(title.to_owned()),
            project_display_name: project_name.to_owned(),
            workspace_directory: format!("/repo/{title}"),
            status: "done".to_owned(),
            host_id: host.to_owned(),
            ..Default::default()
        }
    }

    fn agent(id: &str, title: &str, host: &str, workspace: &str, updated: &str) -> AgentSnapshot {
        AgentSnapshot {
            id: id.to_owned(),
            provider: "codex".to_owned(),
            cwd: "/repo/ait".to_owned(),
            workspace_id: Some(workspace.to_owned()),
            model: Some("gpt-5".to_owned()),
            status: "idle".to_owned(),
            title: Some(title.to_owned()),
            updated_at: Some(updated.to_owned()),
            host_id: host.to_owned(),
            ..Default::default()
        }
    }

    fn host_label(host: &str) -> String {
        match host {
            "local" => "Local".to_owned(),
            "node-b" => "RemoteB".to_owned(),
            other => other.to_owned(),
        }
    }

    fn sample_model() -> TaskBoardModel {
        let workspaces = vec![
            workspace("w1", "ait", "p1", "Ait", "local"),
            workspace("w2", "docs", "p2", "Docs", "node-b"),
        ];
        let mut needs = agent("a-needs", "Fix permission", "local", "w1", "2026-12-21T10:00:00Z");
        needs.requires_attention = true;
        needs.attention_reason = Some("permission".to_owned());
        needs.status = "needs_input".to_owned();
        let mut running = agent("a-run", "Build feature", "local", "w1", "2026-12-21T11:00:00Z");
        running.status = "running".to_owned();
        let mut attention =
            agent("a-review", "Review diff", "local", "w1", "2026-12-21T09:00:00Z");
        attention.requires_attention = true;
        attention.attention_reason = Some("finished".to_owned());
        let mut failed = agent("a-failed", "Broken worker", "node-b", "w2", "2026-12-21T08:00:00Z");
        failed.status = "error".to_owned();
        let mut child = agent(
            "a-child",
            "Child helper",
            "local",
            "w1",
            "2026-12-21T12:00:00Z",
        );
        child.parent_agent_id = Some("a-run".to_owned());
        child.status = "running".to_owned();
        let mut done = agent("a-done", "Ship docs", "node-b", "w2", "2026-12-21T07:00:00Z");
        done.status = "idle".to_owned();
        let mut archived = agent("a-arch", "Archived task", "local", "w1", "2026-12-21T13:00:00Z");
        archived.archived_at = Some("2026-12-21T14:00:00Z".to_owned());
        build_task_board(
            &[needs, running, attention, failed, child, done, archived],
            &workspaces,
            &host_label,
        )
    }

    #[test]
    fn lanes_follow_ait_bucket_semantics() {
        assert_eq!(task_lane(StatusBucket::NeedsInput), TaskLane::NeedsAction);
        assert_eq!(task_lane(StatusBucket::Running), TaskLane::Running);
        assert_eq!(task_lane(StatusBucket::Attention), TaskLane::Review);
        assert_eq!(task_lane(StatusBucket::Failed), TaskLane::Review);
        assert_eq!(task_lane(StatusBucket::Done), TaskLane::Done);
    }

    #[test]
    fn builds_tree_aggregates_child_and_excludes_archived() {
        let model = sample_model();
        assert_eq!(model.len(), 6);
        assert_eq!(model.roots.len(), 5);
        assert!(model.find(&task_key("local", "a-arch")).is_none());

        let run = model.find(&task_key("local", "a-run")).expect("running root");
        assert_eq!(run.children.len(), 1);
        assert_eq!(run.children[0].agent.id, "a-child");
        assert_eq!(
            run.children[0].parent_key.as_deref(),
            Some(task_key("local", "a-run").as_str())
        );
        // Child is newer and running, so the aggregated activity is the child's timestamp.
        assert_eq!(run.activity_at, "2026-12-21T12:00:00Z");
        assert_eq!(run.host_label, "Local");
        assert_eq!(run.project_name, "Ait");
        assert_eq!(run.workspace_name, "ait");

        // A needs_input child lifts its parent bucket/lane.
        let mut child_needs = agent(
            "a-child2",
            "Child waiting",
            "local",
            "w1",
            "2026-12-21T15:00:00Z",
        );
        child_needs.parent_agent_id = Some("a-root".to_owned());
        child_needs.requires_attention = true;
        child_needs.attention_reason = Some("permission".to_owned());
        let mut parent = agent("a-root", "Parent root", "local", "w1", "2026-12-21T10:00:00Z");
        parent.status = "running".to_owned();
        let model = build_task_board(
            &[parent, child_needs],
            &[workspace("w1", "ait", "p1", "Ait", "local")],
            &host_label,
        );
        let root = &model.roots[0];
        assert_eq!(root.own_bucket, StatusBucket::Running);
        assert_eq!(root.bucket, StatusBucket::NeedsInput);
        assert_eq!(task_lane(root.bucket), TaskLane::NeedsAction);
        assert_eq!(root.activity_at, "2026-12-21T15:00:00Z");
    }

    #[test]
    fn cross_host_unique_parent_and_cycles_stay_visible() {
        let workspaces = vec![
            workspace("w1", "ait", "p1", "Ait", "local"),
            workspace("w2", "remote", "p1", "Ait", "node-b"),
        ];
        let mut child = agent("child", "Cross host child", "node-b", "w2", "2026-12-21T10:00:00Z");
        child.parent_agent_id = Some("parent".to_owned());
        let parent = agent("parent", "Local parent", "local", "w1", "2026-12-21T09:00:00Z");
        let model = build_task_board(&[parent, child], &workspaces, &host_label);
        assert_eq!(model.roots.len(), 1);
        assert_eq!(model.roots[0].agent.id, "parent");
        assert_eq!(model.roots[0].children[0].agent.id, "child");
        assert_eq!(model.roots[0].children[0].host_label, "RemoteB");

        // Cycle: both tasks remain visible roots instead of disappearing.
        let mut a = agent("cyc-a", "Cycle A", "local", "w1", "2026-12-21T09:00:00Z");
        a.parent_agent_id = Some("cyc-b".to_owned());
        let mut b = agent("cyc-b", "Cycle B", "local", "w1", "2026-12-21T10:00:00Z");
        b.parent_agent_id = Some("cyc-a".to_owned());
        let model = build_task_board(&[a, b], &workspaces, &host_label);
        assert_eq!(model.roots.len(), 2);
    }

    #[test]
    fn filters_by_host_project_and_search_across_family() {
        let model = sample_model();
        let host_remote = filter_task_board(
            &model.roots,
            &TaskFilters {
                host_id: Some("node-b".to_owned()),
                ..Default::default()
            },
        );
        let ids: Vec<&str> = host_remote
            .iter()
            .map(|task| task.agent.id.as_str())
            .collect();
        assert_eq!(ids, vec!["a-failed", "a-done"]);

        let project = filter_task_board(
            &model.roots,
            &TaskFilters {
                project_key: Some(task_key("local", "project:p1")),
                ..Default::default()
            },
        );
        assert_eq!(project.len(), 3);

        // Searching a child's title still shows the whole parent family root.
        let search = filter_task_board(
            &model.roots,
            &TaskFilters {
                search: "helper".to_owned(),
                ..Default::default()
            },
        );
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].agent.id, "a-run");

        let cwd = filter_task_board(
            &model.roots,
            &TaskFilters {
                search: "root repo /repo/ait".to_owned(),
                ..Default::default()
            },
        );
        assert!(cwd.is_empty(), "multi-word search must match all words");

        let by_model = filter_task_board(
            &model.roots,
            &TaskFilters {
                search: "gpt-5 remoteB".to_owned(),
                ..Default::default()
            },
        );
        assert_eq!(by_model.len(), 2);
    }

    #[test]
    fn sorts_lanes_then_recent_or_oldest() {
        let model = sample_model();
        let recent = filter_task_board(&model.roots, &TaskFilters::default());
        let lanes: Vec<TaskLane> = recent.iter().map(|task| task_lane(task.bucket)).collect();
        assert_eq!(
            lanes,
            vec![
                TaskLane::NeedsAction,
                TaskLane::Running,
                TaskLane::Review,
                TaskLane::Review,
                TaskLane::Done
            ]
        );
        assert_eq!(recent[2].agent.id, "a-review");
        assert_eq!(recent[3].agent.id, "a-failed");

        let oldest = filter_task_board(
            &model.roots,
            &TaskFilters {
                sort: TaskSort::Oldest,
                ..Default::default()
            },
        );
        let review_ids: Vec<&str> = oldest
            .iter()
            .filter(|task| task_lane(task.bucket) == TaskLane::Review)
            .map(|task| task.agent.id.as_str())
            .collect();
        assert_eq!(review_ids, vec!["a-failed", "a-review"]);
    }

    #[test]
    fn flatten_and_project_options_and_lane_counts() {
        let model = sample_model();
        let visible = filter_task_board(&model.roots, &TaskFilters::default());
        let counts = lane_counts(&visible);
        assert_eq!(counts[0], (TaskLane::NeedsAction, 1));
        assert_eq!(counts[1], (TaskLane::Running, 1));
        assert_eq!(counts[2], (TaskLane::Review, 2));
        assert_eq!(counts[3], (TaskLane::Done, 1));

        let rows = flatten_visible_rows(&visible, true);
        assert_eq!(rows.len(), 6);
        let child = rows
            .iter()
            .find(|row| row.task.agent.id == "a-child")
            .expect("child row");
        assert_eq!(child.depth, 1);
        assert_eq!(child.parent_title.as_deref(), Some("Build feature"));
        let roots_only = flatten_visible_rows(&visible, false);
        assert_eq!(roots_only.len(), 5);
        assert!(roots_only.iter().all(|row| row.depth == 0));

        let projects = project_options(&model.roots, None);
        assert_eq!(projects.len(), 2);
        let local_projects = project_options(&model.roots, Some("local"));
        assert_eq!(local_projects.len(), 1);
    }

    #[test]
    fn task_actions_match_active_subtree_and_attention() {
        let mut attention = agent("a1", "Needs read", "local", "w1", "t");
        attention.requires_attention = true;
        attention.attention_reason = Some("finished".to_owned());
        let task = BoardTask {
            key: task_key("local", "a1"),
            host_id: "local".to_owned(),
            host_label: "Local".to_owned(),
            project_key: "p".to_owned(),
            project_name: "P".to_owned(),
            workspace_name: "W".to_owned(),
            parent_key: None,
            own_bucket: StatusBucket::Attention,
            bucket: StatusBucket::Attention,
            activity_at: "t".to_owned(),
            children: Vec::new(),
            agent: attention,
        };
        let actions = task_actions(&task);
        assert!(actions.read);
        assert!(actions.archive);
        assert!(!actions.stop);

        let mut running = task.clone();
        running.agent.status = "running".to_owned();
        running.own_bucket = StatusBucket::Running;
        running.agent.requires_attention = false;
        let actions = task_actions(&running);
        assert!(actions.stop);
        assert!(!actions.archive);
        assert!(!actions.read);

        // An active child blocks archiving the parent.
        let mut parent = task.clone();
        parent.bucket = StatusBucket::Attention;
        parent.children = vec![running];
        assert!(!task_actions(&parent).archive);
    }

    #[test]
    fn active_turn_error_attention_and_bucket_order_match_ait() {
        let mut running = agent("a-turn", "Turn", "local", "w1", "t");
        running.active_turn = Some(serde_json::json!({"turnId": "turn-1", "startedAt": null}));
        assert_eq!(task_own_bucket(&running), StatusBucket::Running);
        assert!(task_agent_active(&running));

        let mut failed = agent("a-err", "Err", "local", "w1", "t");
        failed.requires_attention = true;
        failed.attention_reason = Some("error".to_owned());
        assert_eq!(task_own_bucket(&failed), StatusBucket::Failed);

        let priorities: Vec<usize> = [
            StatusBucket::NeedsInput,
            StatusBucket::Failed,
            StatusBucket::Running,
            StatusBucket::Attention,
            StatusBucket::Done,
        ]
        .into_iter()
        .map(lane_priority)
        .collect();
        assert_eq!(priorities, vec![0, 1, 2, 3, 4]);
    }
}
