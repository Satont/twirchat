use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_LAYOUT_PANELS: usize = 64;
pub const MAX_FEED_SOURCES: usize = 64;
const TOTAL_FLEX: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedPaneSource {
    pub channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PanelContent {
    Main,
    #[serde(rename_all = "camelCase")]
    Watched {
        channel_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account_id: Option<String>,
    },
    Feed {
        sources: Vec<WatchedPaneSource>,
    },
    Empty,
}

impl PanelContent {
    pub fn watched(channel_id: impl Into<String>, account_id: Option<String>) -> Self {
        Self::Watched {
            channel_id: channel_id.into(),
            account_id,
        }
    }

    pub fn watched_sources(&self) -> Vec<WatchedPaneSource> {
        match self {
            PanelContent::Watched {
                channel_id,
                account_id,
            } => vec![WatchedPaneSource {
                channel_id: channel_id.clone(),
                account_id: account_id.clone(),
            }],
            PanelContent::Feed { sources } => sources.clone(),
            PanelContent::Main | PanelContent::Empty => Vec::new(),
        }
    }

    pub fn from_sources(sources: Vec<WatchedPaneSource>) -> Self {
        if sources.len() > 1 {
            PanelContent::Feed { sources }
        } else if let Some(first) = sources.into_iter().next() {
            PanelContent::Watched {
                channel_id: first.channel_id,
                account_id: first.account_id,
            }
        } else {
            PanelContent::Empty
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LayoutNode {
    #[serde(rename_all = "camelCase")]
    Split {
        id: String,
        direction: SplitDirection,
        children: Vec<LayoutNode>,
        flex: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_size: Option<f32>,
    },
    #[serde(rename_all = "camelCase")]
    Panel {
        id: String,
        content: PanelContent,
        flex: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutMeta {
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedChannelsLayout {
    pub version: u8,
    pub root: LayoutNode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<LayoutMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayoutError {
    #[error("layout exceeds maximum panel limit of {MAX_LAYOUT_PANELS}")]
    MaxPanelsExceeded,
    #[error("duplicate layout node id: {0}")]
    DuplicateNodeId(String),
    #[error("invalid node flex value on node {0}")]
    InvalidFlex(String),
    #[error("split node {0} has no children")]
    EmptySplit(String),
    #[error("panel not found: {0}")]
    PanelNotFound(String),
    #[error("cannot close the only remaining panel")]
    CannotCloseLastPanel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSide {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDirection {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelRef<'a> {
    pub id: &'a str,
    pub content: &'a PanelContent,
    pub flex: f32,
}

impl LayoutNode {
    pub fn id(&self) -> &str {
        match self {
            LayoutNode::Split { id, .. } | LayoutNode::Panel { id, .. } => id,
        }
    }

    pub fn flex(&self) -> f32 {
        match self {
            LayoutNode::Split { flex, .. } | LayoutNode::Panel { flex, .. } => *flex,
        }
    }

    pub fn set_flex(&mut self, value: f32) {
        match self {
            LayoutNode::Split { flex, .. } | LayoutNode::Panel { flex, .. } => *flex = value,
        }
    }

    pub fn new_panel(content: PanelContent, flex: f32) -> Self {
        LayoutNode::Panel {
            id: Uuid::new_v4().to_string(),
            content,
            flex,
        }
    }

    pub fn find_node(&self, target_id: &str) -> Option<&LayoutNode> {
        if self.id() == target_id {
            return Some(self);
        }
        if let LayoutNode::Split { children, .. } = self {
            for child in children {
                if let Some(found) = child.find_node(target_id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn find_node_mut(&mut self, target_id: &str) -> Option<&mut LayoutNode> {
        if self.id() == target_id {
            return Some(self);
        }
        if let LayoutNode::Split { children, .. } = self {
            for child in children {
                if let Some(found) = child.find_node_mut(target_id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn collect_panels<'a>(&'a self, out: &mut Vec<PanelRef<'a>>) {
        match self {
            LayoutNode::Panel { id, content, flex } => out.push(PanelRef {
                id,
                content,
                flex: *flex,
            }),
            LayoutNode::Split { children, .. } => {
                for child in children {
                    child.collect_panels(out);
                }
            }
        }
    }

    pub fn panel_count(&self) -> usize {
        match self {
            LayoutNode::Panel { .. } => 1,
            LayoutNode::Split { children, .. } => {
                children.iter().map(LayoutNode::panel_count).sum()
            }
        }
    }

    pub fn active_watched_channel_ids(&self) -> Vec<String> {
        let mut panels = Vec::new();
        self.collect_panels(&mut panels);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for panel in panels {
            for source in panel.content.watched_sources() {
                if seen.insert(source.channel_id.clone()) {
                    out.push(source.channel_id);
                }
            }
        }
        out
    }

    pub fn validate(&self) -> Result<(), LayoutError> {
        if self.panel_count() > MAX_LAYOUT_PANELS {
            return Err(LayoutError::MaxPanelsExceeded);
        }
        let mut ids = HashSet::new();
        self.validate_recursive(&mut ids)
    }

    fn validate_recursive(&self, ids: &mut HashSet<String>) -> Result<(), LayoutError> {
        if !ids.insert(self.id().to_string()) {
            return Err(LayoutError::DuplicateNodeId(self.id().to_string()));
        }
        let flex = self.flex();
        if !flex.is_finite() || flex <= 0.0 || flex > TOTAL_FLEX {
            return Err(LayoutError::InvalidFlex(self.id().to_string()));
        }
        if let LayoutNode::Split { id, children, .. } = self {
            if children.is_empty() {
                return Err(LayoutError::EmptySplit(id.clone()));
            }
            for child in children {
                child.validate_recursive(ids)?;
            }
        }
        Ok(())
    }

    /// Splits the target panel. If its parent is already a split in the same direction,
    /// inserts a sibling directly after it and halves the target's flex; otherwise wraps
    /// both panels in a new split node.
    pub fn split_panel(
        &mut self,
        panel_id: &str,
        direction: SplitDirection,
        new_content: PanelContent,
    ) -> Result<String, LayoutError> {
        if self.panel_count() >= MAX_LAYOUT_PANELS {
            return Err(LayoutError::MaxPanelsExceeded);
        }
        let new_panel_id = Uuid::new_v4().to_string();
        if self.split_panel_inner(panel_id, direction, &new_panel_id, &new_content) {
            Ok(new_panel_id)
        } else {
            Err(LayoutError::PanelNotFound(panel_id.to_string()))
        }
    }

    fn split_panel_inner(
        &mut self,
        panel_id: &str,
        direction: SplitDirection,
        new_panel_id: &str,
        new_content: &PanelContent,
    ) -> bool {
        match self {
            LayoutNode::Panel { id, .. } if id == panel_id => {
                let outer_flex = self.flex();
                let mut existing = std::mem::replace(
                    self,
                    LayoutNode::Panel {
                        id: String::new(),
                        content: PanelContent::Empty,
                        flex: 100.0,
                    },
                );
                existing.set_flex(50.0);
                let inserted = LayoutNode::Panel {
                    id: new_panel_id.to_string(),
                    content: new_content.clone(),
                    flex: 50.0,
                };
                *self = LayoutNode::Split {
                    id: Uuid::new_v4().to_string(),
                    direction,
                    children: vec![existing, inserted],
                    flex: outer_flex,
                    min_size: None,
                };
                true
            }
            LayoutNode::Panel { .. } => false,
            LayoutNode::Split {
                direction: split_dir,
                children,
                ..
            } => {
                if *split_dir == direction
                    && let Some(pos) = children
                        .iter()
                        .position(|c| matches!(c, LayoutNode::Panel { id, .. } if id == panel_id))
                {
                    let half = children[pos].flex() / 2.0;
                    children[pos].set_flex(half);
                    children.insert(
                        pos + 1,
                        LayoutNode::Panel {
                            id: new_panel_id.to_string(),
                            content: new_content.clone(),
                            flex: half,
                        },
                    );
                    normalize_flex(children);
                    return true;
                }
                for child in children.iter_mut() {
                    if child.split_panel_inner(panel_id, direction, new_panel_id, new_content) {
                        return true;
                    }
                }
                false
            }
        }
    }

    /// Closes a panel and collapses any parent split reduced to a single child.
    pub fn close_panel(&mut self, panel_id: &str) -> Result<(), LayoutError> {
        if self.panel_count() <= 1 {
            return if self.id() == panel_id {
                Err(LayoutError::CannotCloseLastPanel)
            } else {
                Err(LayoutError::PanelNotFound(panel_id.to_string()))
            };
        }
        if self.find_node(panel_id).is_none() {
            return Err(LayoutError::PanelNotFound(panel_id.to_string()));
        }
        let outer_flex = self.flex();
        let placeholder = LayoutNode::Panel {
            id: String::new(),
            content: PanelContent::Empty,
            flex: outer_flex,
        };
        let owned = std::mem::replace(self, placeholder);
        match remove_node_recursive(owned, panel_id) {
            Some(mut remaining) => {
                remaining.set_flex(outer_flex);
                *self = remaining;
                Ok(())
            }
            None => Err(LayoutError::CannotCloseLastPanel),
        }
    }

    pub fn replace_panel(&mut self, panel_id: &str, new_content: PanelContent) -> bool {
        if let Some(LayoutNode::Panel { content, .. }) = self.find_node_mut(panel_id) {
            *content = new_content;
            true
        } else {
            false
        }
    }

    pub fn dock_panel(&self, source_id: &str, target_id: &str, side: DockSide) -> Option<Self> {
        if source_id == target_id {
            return None;
        }
        let source = match self.find_node(source_id)? {
            LayoutNode::Panel { .. } => self.find_node(source_id)?.clone(),
            LayoutNode::Split { .. } => return None,
        };
        let target = match self.find_node(target_id)? {
            LayoutNode::Panel { .. } => self.find_node(target_id)?.clone(),
            LayoutNode::Split { .. } => return None,
        };

        if side == DockSide::Center {
            let mut moved_source = source.clone();
            moved_source.set_flex(target.flex());
            let mut moved_target = target.clone();
            moved_target.set_flex(source.flex());
            return Some(swap_nodes(
                self.clone(),
                source_id,
                target_id,
                &moved_source,
                &moved_target,
            ));
        }

        let mut remaining = remove_node_recursive(self.clone(), source_id)?;
        let direction = match side {
            DockSide::Left | DockSide::Right => SplitDirection::Vertical,
            DockSide::Top | DockSide::Bottom => SplitDirection::Horizontal,
            DockSide::Center => unreachable!(),
        };
        let insert_before = matches!(side, DockSide::Left | DockSide::Top);
        if insert_docked_node(&mut remaining, target_id, source, direction, insert_before) {
            remaining.set_flex(self.flex());
            Some(remaining)
        } else {
            None
        }
    }
}

impl WatchedChannelsLayout {
    pub fn default_for_tab(tab_id: &str, is_known_watched_channel: bool, now_ms: i64) -> Self {
        let content = if tab_id == "home" {
            PanelContent::Main
        } else if is_known_watched_channel {
            PanelContent::watched(tab_id, None)
        } else {
            PanelContent::Empty
        };
        Self {
            version: 2,
            root: LayoutNode::new_panel(content, TOTAL_FLEX),
            meta: Some(LayoutMeta {
                created_at: now_ms,
                updated_at: now_ms,
                migrated_from: None,
            }),
        }
    }

    pub fn collect_panels(&self) -> Vec<PanelRef<'_>> {
        let mut out = Vec::new();
        self.root.collect_panels(&mut out);
        out
    }

    pub fn main_panel_count(&self) -> usize {
        self.collect_panels()
            .into_iter()
            .filter(|panel| matches!(panel.content, PanelContent::Main))
            .count()
    }

    pub fn contains_main_panel(&self) -> bool {
        self.main_panel_count() > 0
    }

    pub fn is_sole_main_panel(&self, panel_id: &str) -> bool {
        let panels = self.collect_panels();
        let main_count = panels
            .iter()
            .filter(|panel| matches!(panel.content, PanelContent::Main))
            .count();
        main_count == 1
            && panels
                .iter()
                .any(|panel| panel.id == panel_id && matches!(panel.content, PanelContent::Main))
    }

    /// Repairs a `home` ("My channels") layout that lost its `PanelContent::Main` panel.
    /// Single-panel layouts restore the root panel in-place; split layouts prepend a
    /// `PanelContent::Main` panel so user splits are preserved. Returns `true` if modified.
    pub fn ensure_home_main_panel(&mut self) -> bool {
        if self.contains_main_panel() {
            return false;
        }
        match &mut self.root {
            LayoutNode::Panel { content, .. } => {
                *content = PanelContent::Main;
            }
            LayoutNode::Split { .. } => {
                let outer_flex = self.root.flex();
                let mut existing = std::mem::replace(
                    &mut self.root,
                    LayoutNode::new_panel(PanelContent::Main, TOTAL_FLEX),
                );
                existing.set_flex(50.0);
                let main_panel = LayoutNode::new_panel(PanelContent::Main, 50.0);
                self.root = LayoutNode::Split {
                    id: Uuid::new_v4().to_string(),
                    direction: SplitDirection::Vertical,
                    children: vec![main_panel, existing],
                    flex: outer_flex,
                    min_size: None,
                };
            }
        }
        true
    }

    pub fn active_watched_channel_ids(&self) -> Vec<String> {
        self.root.active_watched_channel_ids()
    }

    pub fn validate(&self) -> Result<(), LayoutError> {
        self.root.validate()
    }
}

pub fn normalize_flex(children: &mut [LayoutNode]) {
    if children.is_empty() {
        return;
    }
    let total: f32 = children.iter().map(LayoutNode::flex).sum();
    if !total.is_finite() || total <= 0.0 {
        let equal = TOTAL_FLEX / children.len() as f32;
        for child in children {
            child.set_flex(equal);
        }
    } else {
        let factor = TOTAL_FLEX / total;
        for child in children {
            let scaled = child.flex() * factor;
            child.set_flex(scaled);
        }
    }
}

pub fn resized_pair(
    flexes: &[f32],
    index: usize,
    delta_px: f32,
    pair_pixels: f32,
    minimum_pixels: f32,
) -> Vec<f32> {
    if !pair_pixels.is_finite()
        || pair_pixels <= 0.0
        || !delta_px.is_finite()
        || index + 1 >= flexes.len()
    {
        return flexes.to_vec();
    }
    let mut next = flexes.to_vec();
    let total = next[index] + next[index + 1];
    let minimum = total * (minimum_pixels / pair_pixels).min(0.45);
    let left = (next[index] + (total * delta_px) / pair_pixels).clamp(minimum, total - minimum);
    next[index] = left;
    next[index + 1] = total - left;
    next
}

pub fn directional_focus_target(
    root: &LayoutNode,
    panel_id: &str,
    direction: FocusDirection,
    preferred: &HashMap<String, String>,
) -> Option<String> {
    let axis = match direction {
        FocusDirection::Left | FocusDirection::Right => SplitDirection::Vertical,
        FocusDirection::Up | FocusDirection::Down => SplitDirection::Horizontal,
    };
    let delta: isize = match direction {
        FocusDirection::Left | FocusDirection::Up => -1,
        FocusDirection::Right | FocusDirection::Down => 1,
    };

    let mut path: Vec<(&LayoutNode, usize)> = Vec::new();
    fn find_path<'a>(
        node: &'a LayoutNode,
        target: &str,
        path: &mut Vec<(&'a LayoutNode, usize)>,
    ) -> bool {
        match node {
            LayoutNode::Panel { id, .. } => id == target,
            LayoutNode::Split { children, .. } => {
                for (index, child) in children.iter().enumerate() {
                    path.push((node, index));
                    if find_path(child, target, path) {
                        return true;
                    }
                    path.pop();
                }
                false
            }
        }
    }

    if !find_path(root, panel_id, &mut path) {
        return None;
    }

    for (split_node, child_idx) in path.into_iter().rev() {
        let LayoutNode::Split {
            direction: split_dir,
            children,
            ..
        } = split_node
        else {
            continue;
        };
        if *split_dir != axis {
            continue;
        }
        let next_idx = child_idx as isize + delta;
        if next_idx < 0 || next_idx as usize >= children.len() {
            continue;
        }
        let mut cursor = &children[next_idx as usize];
        while let LayoutNode::Split {
            id,
            direction: inner_dir,
            children: inner_children,
            ..
        } = cursor
        {
            if let Some(pref_id) = preferred.get(id)
                && let Some(found) = inner_children.iter().find(|c| c.id() == pref_id)
            {
                cursor = found;
                continue;
            }
            let pick = if *inner_dir == axis && delta < 0 {
                inner_children.len().saturating_sub(1)
            } else {
                0
            };
            cursor = inner_children.get(pick)?;
        }
        return Some(cursor.id().to_string());
    }

    None
}

fn remove_node_recursive(node: LayoutNode, target_id: &str) -> Option<LayoutNode> {
    if node.id() == target_id {
        return None;
    }
    match node {
        LayoutNode::Panel { .. } => Some(node),
        LayoutNode::Split {
            id,
            direction,
            children,
            flex,
            min_size,
        } => {
            let mut kept: Vec<LayoutNode> = children
                .into_iter()
                .filter_map(|child| remove_node_recursive(child, target_id))
                .collect();
            if kept.is_empty() {
                None
            } else if kept.len() == 1 {
                let mut only = kept.pop()?;
                only.set_flex(flex);
                Some(only)
            } else {
                normalize_flex(&mut kept);
                Some(LayoutNode::Split {
                    id,
                    direction,
                    children: kept,
                    flex,
                    min_size,
                })
            }
        }
    }
}

fn swap_nodes(
    node: LayoutNode,
    source_id: &str,
    target_id: &str,
    moved_source: &LayoutNode,
    moved_target: &LayoutNode,
) -> LayoutNode {
    if node.id() == source_id {
        return moved_target.clone();
    }
    if node.id() == target_id {
        return moved_source.clone();
    }
    match node {
        LayoutNode::Panel { .. } => node,
        LayoutNode::Split {
            id,
            direction,
            children,
            flex,
            min_size,
        } => LayoutNode::Split {
            id,
            direction,
            children: children
                .into_iter()
                .map(|c| swap_nodes(c, source_id, target_id, moved_source, moved_target))
                .collect(),
            flex,
            min_size,
        },
    }
}

fn insert_docked_node(
    node: &mut LayoutNode,
    target_id: &str,
    mut source: LayoutNode,
    direction: SplitDirection,
    insert_before: bool,
) -> bool {
    match node {
        LayoutNode::Panel { id, .. } if id == target_id => {
            let outer_flex = node.flex();
            let mut destination = std::mem::replace(
                node,
                LayoutNode::Panel {
                    id: String::new(),
                    content: PanelContent::Empty,
                    flex: 100.0,
                },
            );
            destination.set_flex(50.0);
            source.set_flex(50.0);
            let children = if insert_before {
                vec![source, destination]
            } else {
                vec![destination, source]
            };
            *node = LayoutNode::Split {
                id: Uuid::new_v4().to_string(),
                direction,
                children,
                flex: outer_flex,
                min_size: None,
            };
            true
        }
        LayoutNode::Panel { .. } => false,
        LayoutNode::Split {
            direction: split_dir,
            children,
            ..
        } => {
            if *split_dir == direction
                && let Some(pos) = children
                    .iter()
                    .position(|c| matches!(c, LayoutNode::Panel { id, .. } if id == target_id))
            {
                let half = children[pos].flex() / 2.0;
                children[pos].set_flex(half);
                source.set_flex(half);
                let insert_at = if insert_before { pos } else { pos + 1 };
                children.insert(insert_at, source);
                normalize_flex(children);
                return true;
            }
            for child in children.iter_mut() {
                if child.find_node(target_id).is_some() {
                    return insert_docked_node(child, target_id, source, direction, insert_before);
                }
            }
            false
        }
    }
}
