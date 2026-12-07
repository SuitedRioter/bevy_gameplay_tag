//! World 作用域的层级 GameplayTag 注册表（`Resource`）。

use std::collections::{HashMap, HashSet};

use bevy_ecs::resource::Resource;
use log::warn;

use crate::{
    GameplayTag, GameplayTagContainer, GameplayTagTableRow, TagRegisterError, TagResolveError,
    tag::{normalize_tag_key, parse_tag_segments},
};

/// 由 [`GameplayTagRegistry`] 管理的层级标签树中的单个节点。
#[derive(Clone, Debug)]
pub struct TagNode {
    id: GameplayTag,
    full_name: Box<str>,
    short_name: Box<str>,
    description: Box<str>,
    parent: Option<GameplayTag>,
    children: Vec<GameplayTag>,
    is_explicit: bool,
    /// 固定的分发顺序：`[self, parent, grandparent, ..., root]`。
    ancestors_chain: Box<[GameplayTag]>,
    /// 严格升序排列的祖先标签（不包含 `self`）。
    parents_sorted: Box<[GameplayTag]>,
}

impl TagNode {
    /// 返回该节点的运行时 [`GameplayTag`] 句柄。
    #[inline]
    pub const fn id(&self) -> GameplayTag {
        self.id
    }

    /// 返回规范的点分标签全名（例如 `"Status.Debuff.Burn"`）。
    #[inline]
    pub fn full_name(&self) -> &str {
        &self.full_name
    }

    /// 返回叶子分段名称（例如 `"Burn"`）。
    #[inline]
    pub fn short_name(&self) -> &str {
        &self.short_name
    }

    /// 返回该标签注册的可选描述。
    #[inline]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// 返回直接父标签；若为根标签则返回 `None`。
    #[inline]
    pub const fn parent(&self) -> Option<GameplayTag> {
        self.parent
    }

    /// 返回注册在该节点下的直接子标签列表。
    #[inline]
    pub fn children(&self) -> &[GameplayTag] {
        &self.children
    }

    /// 若该标签是显式注册的（而非仅作为父节点自动创建），则返回 `true`。
    #[inline]
    pub const fn is_explicit(&self) -> bool {
        self.is_explicit
    }

    /// 返回 `[self, parent, grandparent, ..., root]`。
    #[inline]
    pub fn ancestors_chain(&self) -> &[GameplayTag] {
        &self.ancestors_chain
    }

    /// 返回已排序的祖先标签列表（不包含 `self`）。
    #[inline]
    pub fn parents_sorted(&self) -> &[GameplayTag] {
        &self.parents_sorted
    }
}

/// 存储 GameplayTag 层级结构与查找表的 World 作用域注册表。
///
/// 使用 Bevy [`Resource`] 替代全局静态标签管理器，确保多个
/// [`bevy_ecs::world::World`] 实例及并行测试之间完全隔离。
#[derive(Resource, Default, Debug)]
pub struct GameplayTagRegistry {
    nodes: Vec<TagNode>,
    lookup: HashMap<Box<str>, GameplayTag>,
    roots: Vec<GameplayTag>,
    registration_version: u64,
    warned_missing: HashSet<Box<str>>,
}

impl GameplayTagRegistry {
    /// 创建一个空的标签注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册一个点分 GameplayTag，并自动创建缺失的隐式父标签。
    pub fn register(&mut self, name: &str) -> Result<GameplayTag, TagRegisterError> {
        self.register_with_desc(name, "")
    }

    /// 注册一个带可选描述的点分 GameplayTag。
    pub fn register_with_desc(
        &mut self,
        name: &str,
        desc: impl Into<Box<str>>,
    ) -> Result<GameplayTag, TagRegisterError> {
        let segments = parse_tag_segments(name)?;
        let desc = desc.into();

        let mut parent_id: Option<GameplayTag> = None;
        let mut full_name = String::new();
        let mut leaf_id: Option<GameplayTag> = None;

        for (i, segment) in segments.iter().enumerate() {
            let is_leaf = i + 1 == segments.len();
            if i == 0 {
                full_name.push_str(segment);
            } else {
                full_name.push('.');
                full_name.push_str(segment);
            }

            let key = normalize_tag_key(&full_name);
            if let Some(&existing_id) = self.lookup.get(key.as_str()) {
                if is_leaf {
                    let node = &mut self.nodes[existing_id.index()];
                    node.is_explicit = true;
                    if !desc.is_empty() {
                        node.description = desc.clone();
                    }
                }
                parent_id = Some(existing_id);
                leaf_id = Some(existing_id);
            } else {
                let new_id = GameplayTag::from_index(self.nodes.len())?;

                let mut ancestors_chain = Vec::with_capacity(i + 1);
                ancestors_chain.push(new_id);
                let mut parents_sorted = Vec::with_capacity(i);

                if let Some(pid) = parent_id {
                    let parent_node = &self.nodes[pid.index()];
                    ancestors_chain.extend_from_slice(&parent_node.ancestors_chain);
                    parents_sorted.extend_from_slice(&parent_node.parents_sorted);
                    match parents_sorted.binary_search(&pid) {
                        Ok(_) => {}
                        Err(pos) => parents_sorted.insert(pos, pid),
                    }
                }

                let node = TagNode {
                    id: new_id,
                    full_name: full_name.as_str().into(),
                    short_name: (*segment).into(),
                    description: if is_leaf { desc.clone() } else { "".into() },
                    parent: parent_id,
                    children: Vec::new(),
                    is_explicit: is_leaf,
                    ancestors_chain: ancestors_chain.into_boxed_slice(),
                    parents_sorted: parents_sorted.into_boxed_slice(),
                };

                self.nodes.push(node);
                self.lookup.insert(key.into_boxed_str(), new_id);

                if let Some(pid) = parent_id {
                    self.nodes[pid.index()].children.push(new_id);
                } else {
                    self.roots.push(new_id);
                }

                parent_id = Some(new_id);
                leaf_id = Some(new_id);
            }
        }

        // 即便只是将已有的隐式父节点提升为显式节点，也递增版本号，
        // 以保持与 UE 一致的缓存失效语义。
        self.registration_version = self.registration_version.wrapping_add(1);

        Ok(leaf_id.expect("parse_tag_segments always returns at least one segment"))
    }

    /// 按顺序注册多个 GameplayTag 名称。
    pub fn register_many<I, S>(&mut self, names: I) -> Result<Vec<GameplayTag>, TagRegisterError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out = Vec::new();
        for name in names {
            out.push(self.register(name.as_ref())?);
        }
        Ok(out)
    }

    /// 从标签表行（例如解析后的 JSON 配置条目）注册标签。
    pub fn register_table_rows<I>(&mut self, rows: I) -> Result<Vec<GameplayTag>, TagRegisterError>
    where
        I: IntoIterator<Item = GameplayTagTableRow>,
    {
        let mut out = Vec::new();
        for row in rows {
            out.push(self.register_with_desc(&row.name, row.desc)?);
        }
        Ok(out)
    }

    /// 按名称查找已注册的标签（不区分大小写）。
    ///
    /// 若名称为空/全空白或尚未注册，则返回 `None`。
    pub fn request(&self, name: &str) -> Option<GameplayTag> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let key = normalize_tag_key(trimmed);
        self.lookup.get(key.as_str()).copied()
    }

    /// 按名称查找已注册的标签；若未找到则输出去重后的警告日志。
    pub fn request_or_warn(&mut self, name: &str) -> Option<GameplayTag> {
        if let Some(tag) = self.request(name) {
            return Some(tag);
        }
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            let key = normalize_tag_key(trimmed);
            if self.warned_missing.insert(key.into_boxed_str()) {
                warn!("Requested unregistered GameplayTag: '{trimmed}'");
            }
        }
        None
    }

    /// 若 `tag` 属于当前注册表，则返回 `true`。
    #[inline]
    pub fn contains(&self, tag: GameplayTag) -> bool {
        tag.index() < self.nodes.len()
    }

    /// 返回 `tag` 的元数据；若 `tag` 不在当前注册表中则返回 `None`。
    #[inline]
    pub fn node(&self, tag: GameplayTag) -> Option<&TagNode> {
        self.nodes.get(tag.index())
    }

    /// 返回 `tag` 的规范全名。
    #[inline]
    pub fn name(&self, tag: GameplayTag) -> Option<&str> {
        self.node(tag).map(TagNode::full_name)
    }

    /// 返回 `tag` 的叶子分段名称。
    #[inline]
    pub fn short_name(&self, tag: GameplayTag) -> Option<&str> {
        self.node(tag).map(TagNode::short_name)
    }

    /// 返回为 `tag` 注册的描述。
    #[inline]
    pub fn description(&self, tag: GameplayTag) -> Option<&str> {
        self.node(tag).map(TagNode::description)
    }

    /// 返回 `tag` 的直接父标签（如果有）。
    #[inline]
    pub fn parent(&self, tag: GameplayTag) -> Option<GameplayTag> {
        self.node(tag).and_then(TagNode::parent)
    }

    /// 返回 `tag` 的直接子标签列表。
    #[inline]
    pub fn children(&self, tag: GameplayTag) -> &[GameplayTag] {
        self.node(tag).map_or(&[], TagNode::children)
    }

    /// 返回所有顶层根标签。
    #[inline]
    pub fn roots(&self) -> &[GameplayTag] {
        &self.roots
    }

    /// 返回层级分发链 `[self, parent, grandparent, ..., root]`。
    ///
    /// 顺序严格为从子到根（非字典序），适用于 GameplayCue 路由与计数容器传播。
    #[inline]
    pub fn direct_parent_chain(&self, tag: GameplayTag) -> &[GameplayTag] {
        self.node(tag).map_or(&[], TagNode::ancestors_chain)
    }

    /// 返回 `tag` 的已排序祖先标签（不包含 `tag` 本身）。
    #[inline]
    pub fn parents(&self, tag: GameplayTag) -> &[GameplayTag] {
        self.node(tag).map_or(&[], TagNode::parents_sorted)
    }

    /// 若 `tag` 等于 `tag_to_check` 或以 `tag_to_check` 为祖先，则返回 `true`。
    ///
    /// 示例：`Status.Haste` 匹配 `Status`，而 `Status` 不匹配 `Status.Haste`。
    #[inline]
    pub fn matches_tag(&self, tag: GameplayTag, tag_to_check: GameplayTag) -> bool {
        let Some(node) = self.node(tag) else {
            return false;
        };
        tag == tag_to_check || node.parents_sorted.binary_search(&tag_to_check).is_ok()
    }

    /// 若 `tag` 与 `tag_to_check` 为同一个已注册标签，则返回 `true`。
    #[inline]
    pub fn matches_tag_exact(&self, tag: GameplayTag, tag_to_check: GameplayTag) -> bool {
        tag == tag_to_check && self.contains(tag)
    }

    /// 若 `tag` 层级匹配 `container` 中的任意显式标签，则返回 `true`。
    #[inline]
    pub fn matches_any(&self, tag: GameplayTag, container: &GameplayTagContainer) -> bool {
        let Some(node) = self.node(tag) else {
            return false;
        };
        container
            .explicit_tags()
            .iter()
            .any(|&other| tag == other || node.parents_sorted.binary_search(&other).is_ok())
    }

    /// 若 `container` 显式包含 `tag`，则返回 `true`。
    #[inline]
    pub fn matches_any_exact(&self, tag: GameplayTag, container: &GameplayTagContainer) -> bool {
        container.has_tag_exact(tag)
    }

    /// 构建一个以 `tag` 为唯一显式标签、以祖先为 `parent_tags` 的 [`GameplayTagContainer`]。
    pub fn single_tag_container(&self, tag: GameplayTag) -> Option<GameplayTagContainer> {
        let node = self.node(tag)?;
        Some(GameplayTagContainer::from_single_node(
            node.id,
            &node.parents_sorted,
        ))
    }

    /// 返回一个扁平的 [`GameplayTagContainer`]，其 `explicit_tags` 同时包含 `tag` 与全部祖先
    /// （等价于 UE 中的 `RequestGameplayTagParents`）。
    pub fn request_tag_parents(&self, tag: GameplayTag) -> GameplayTagContainer {
        self.single_tag_container(tag)
            .map(|c| c.with_parents())
            .unwrap_or_default()
    }

    /// 将一组标签名称解析为 [`GameplayTagContainer`]。
    pub fn resolve_container<I, S>(&self, names: I) -> Result<GameplayTagContainer, TagResolveError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut container = GameplayTagContainer::new();
        for name in names {
            let name_str = name.as_ref();
            let tag = self
                .request(name_str)
                .ok_or_else(|| TagResolveError::Unregistered {
                    name: name_str.to_owned(),
                })?;
            container.add_tag(tag, self);
        }
        Ok(container)
    }

    /// 遍历所有已注册标签（包含隐式父标签）。
    #[inline]
    pub fn registered_tags(&self) -> impl ExactSizeIterator<Item = GameplayTag> + '_ {
        self.nodes.iter().map(TagNode::id)
    }

    /// 返回按全名不区分大小写排序的所有已注册标签。
    pub fn registered_tags_sorted_by_name(&self) -> Vec<GameplayTag> {
        let mut tags: Vec<GameplayTag> = self.registered_tags().collect();
        tags.sort_by(|&a, &b| {
            let name_a = self.nodes[a.index()].full_name();
            let name_b = self.nodes[b.index()].full_name();
            if name_a.is_ascii() && name_b.is_ascii() {
                name_a
                    .bytes()
                    .map(|c| c.to_ascii_lowercase())
                    .cmp(name_b.bytes().map(|c| c.to_ascii_lowercase()))
            } else {
                normalize_tag_key(name_a).cmp(&normalize_tag_key(name_b))
            }
        });
        tags
    }

    /// 已注册标签节点总数（显式标签 + 隐式父标签）。
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// 若尚未注册任何标签，则返回 `true`。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// 每次调用注册接口时单调递增的版本号。
    ///
    /// 下游缓存（如 CueSet、TagResponseTable）可追踪该值以检测缓存失效。
    #[inline]
    pub const fn registration_version(&self) -> u64 {
        self.registration_version
    }
}
