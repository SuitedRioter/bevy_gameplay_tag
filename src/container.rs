//! 有序的层级 GameplayTag 容器。

use core::slice;

#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;

use crate::{GameplayTag, GameplayTagRegistry};

/// 有序的显式 [`GameplayTag`] 集合，并附带自动展开的隐式祖先标签。
///
/// 由于祖先标签在写入时已预先展开，只读层级查询（`has_tag`、`has_any`、`has_all` 等）
/// 无需借用 [`GameplayTagRegistry`]。
#[derive(Clone, Default, Debug)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagContainer {
    explicit_tags: Vec<GameplayTag>,
    parent_tags: Vec<GameplayTag>,
    mutation_version: u64,
}

impl PartialEq for GameplayTagContainer {
    fn eq(&self, other: &Self) -> bool {
        self.explicit_tags == other.explicit_tags && self.parent_tags == other.parent_tags
    }
}

impl Eq for GameplayTagContainer {}

impl GameplayTagContainer {
    /// 创建一个空容器。
    #[inline]
    pub const fn new() -> Self {
        Self {
            explicit_tags: Vec::new(),
            parent_tags: Vec::new(),
            mutation_version: 0,
        }
    }

    /// 创建一个包含单个标签及其隐式祖先的容器。
    pub fn from_tag(tag: GameplayTag, registry: &GameplayTagRegistry) -> Self {
        let mut container = Self::new();
        container.add_tag(tag, registry);
        container
    }

    /// 从标签迭代器创建容器。
    pub fn from_tags(
        tags: impl IntoIterator<Item = GameplayTag>,
        registry: &GameplayTagRegistry,
    ) -> Self {
        let mut container = Self::new();
        for tag in tags {
            container.add_tag(tag, registry);
        }
        container
    }

    pub(crate) fn from_single_node(tag: GameplayTag, parents_sorted: &[GameplayTag]) -> Self {
        Self {
            explicit_tags: vec![tag],
            parent_tags: parents_sorted.to_vec(),
            mutation_version: 0,
        }
    }

    /// 若容器不含任何显式标签，则返回 `true`。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.explicit_tags.is_empty()
    }

    /// 返回容器中显式标签的数量。
    #[inline]
    pub fn len(&self) -> usize {
        self.explicit_tags.len()
    }

    /// 返回按序排列的只读显式标签切片。
    #[inline]
    pub fn explicit_tags(&self) -> &[GameplayTag] {
        &self.explicit_tags
    }

    /// 返回按序排列的只读隐式祖先标签切片。
    #[inline]
    pub fn parent_tags(&self) -> &[GameplayTag] {
        &self.parent_tags
    }

    /// 每次容器发生变更时单调递增的计数器。
    #[inline]
    pub const fn mutation_version(&self) -> u64 {
        self.mutation_version
    }

    /// 按升序遍历显式标签。
    #[inline]
    pub fn iter(&self) -> slice::Iter<'_, GameplayTag> {
        self.explicit_tags.iter()
    }

    /// 向容器添加 `tag` 并展开其隐式父标签。
    ///
    /// 若 `tag` 此前尚未显式存在，则返回 `true`。
    pub fn add_tag(&mut self, tag: GameplayTag, registry: &GameplayTagRegistry) -> bool {
        match self.explicit_tags.binary_search(&tag) {
            Ok(_) => false,
            Err(pos) => {
                self.explicit_tags.insert(pos, tag);
                self.add_parent_tags(tag, registry);
                self.mark_mutated();
                true
            }
        }
    }

    /// 从容器移除 `tag` 并刷新隐式父标签。
    ///
    /// 若 `tag` 原本显式存在且成功移除，则返回 `true`。
    pub fn remove_tag(&mut self, tag: GameplayTag, registry: &GameplayTagRegistry) -> bool {
        if self.remove_tag_deferred(tag) {
            self.fill_parent_tags(registry);
            true
        } else {
            false
        }
    }

    /// 仅从 `explicit_tags` 移除 `tag`，暂不重建 `parent_tags`。
    ///
    /// 在完成一批延迟移除后，请调用一次 [`Self::fill_parent_tags`]。
    pub fn remove_tag_deferred(&mut self, tag: GameplayTag) -> bool {
        match self.explicit_tags.binary_search(&tag) {
            Ok(pos) => {
                self.explicit_tags.remove(pos);
                self.mark_mutated();
                true
            }
            Err(_) => false,
        }
    }

    /// 根据当前的 `explicit_tags` 重建 `parent_tags`。
    pub fn fill_parent_tags(&mut self, registry: &GameplayTagRegistry) {
        let mut rebuilt = Vec::with_capacity(self.parent_tags.len());
        for &tag in &self.explicit_tags {
            for &parent in registry.parents(tag) {
                if let Err(pos) = rebuilt.binary_search(&parent) {
                    rebuilt.insert(pos, parent);
                }
            }
        }
        if rebuilt != self.parent_tags {
            self.parent_tags = rebuilt;
            self.mark_mutated();
        }
    }

    /// 移除 `tags_to_remove` 中存在的所有显式标签，并统一刷新一次 `parent_tags`。
    ///
    /// 返回实际移除的显式标签数量。
    pub fn remove_tags(
        &mut self,
        tags_to_remove: &GameplayTagContainer,
        registry: &GameplayTagRegistry,
    ) -> usize {
        let mut removed = 0;
        for &tag in &tags_to_remove.explicit_tags {
            if self.remove_tag_deferred(tag) {
                removed += 1;
            }
        }
        if removed > 0 {
            self.fill_parent_tags(registry);
        }
        removed
    }

    /// 将 `other` 中的所有显式标签追加到当前容器。
    pub fn append_tags(&mut self, other: &GameplayTagContainer, registry: &GameplayTagRegistry) {
        for &tag in &other.explicit_tags {
            self.add_tag(tag, registry);
        }
    }

    /// 将 `other_a` 中能与 `other_b` 任一标签层级匹配的显式标签追加到当前容器。
    pub fn append_matching_tags(
        &mut self,
        other_a: &GameplayTagContainer,
        other_b: &GameplayTagContainer,
        registry: &GameplayTagRegistry,
    ) {
        for &tag in &other_a.explicit_tags {
            if registry.matches_any(tag, other_b) {
                self.add_tag(tag, registry);
            }
        }
    }

    /// 返回新容器，包含 `self` 中所有与 `other` 层级匹配的显式标签。
    pub fn filter(&self, other: &GameplayTagContainer, registry: &GameplayTagRegistry) -> Self {
        let mut result = Self::new();
        for &tag in &self.explicit_tags {
            if registry.matches_any(tag, other) {
                result.add_tag(tag, registry);
            }
        }
        result
    }

    /// 返回新容器，包含 `self` 中所有与 `other` 显式标签精确匹配的显式标签。
    pub fn filter_exact(
        &self,
        other: &GameplayTagContainer,
        registry: &GameplayTagRegistry,
    ) -> Self {
        let mut result = Self::new();
        for &tag in &self.explicit_tags {
            if other.has_tag_exact(tag) {
                result.add_tag(tag, registry);
            }
        }
        result
    }

    /// 返回一个扁平容器，将 `explicit_tags` 与 `parent_tags` 合并放入 `explicit_tags`。
    ///
    /// 对应 UE 中的 `GetGameplayTagParents()`。
    pub fn with_parents(&self) -> Self {
        let mut merged = self.explicit_tags.clone();
        for &parent in &self.parent_tags {
            if let Err(pos) = merged.binary_search(&parent) {
                merged.insert(pos, parent);
            }
        }
        Self {
            explicit_tags: merged,
            parent_tags: Vec::new(),
            mutation_version: 0,
        }
    }

    /// 若 `tag` 显式存在或作为隐式父标签存在，则返回 `true`。
    #[inline]
    pub fn has_tag(&self, tag: GameplayTag) -> bool {
        self.explicit_tags.binary_search(&tag).is_ok()
            || self.parent_tags.binary_search(&tag).is_ok()
    }

    /// 若 `tag` 显式存在（忽略隐式父标签），则返回 `true`。
    #[inline]
    pub fn has_tag_exact(&self, tag: GameplayTag) -> bool {
        self.explicit_tags.binary_search(&tag).is_ok()
    }

    /// 若 `self` 层级匹配 `other` 中的任意显式标签，则返回 `true`。
    ///
    /// 当 `other` 为空时返回 `false`。
    #[inline]
    pub fn has_any(&self, other: &GameplayTagContainer) -> bool {
        other.explicit_tags.iter().any(|&tag| self.has_tag(tag))
    }

    /// 若 `self` 显式包含 `other` 中的任意显式标签，则返回 `true`。
    ///
    /// 当 `other` 为空时返回 `false`。
    #[inline]
    pub fn has_any_exact(&self, other: &GameplayTagContainer) -> bool {
        other
            .explicit_tags
            .iter()
            .any(|&tag| self.has_tag_exact(tag))
    }

    /// 若 `self` 层级匹配 `other` 中的全部显式标签，则返回 `true`。
    ///
    /// 当 `other` 为空时返回 `true`。
    #[inline]
    pub fn has_all(&self, other: &GameplayTagContainer) -> bool {
        other.explicit_tags.iter().all(|&tag| self.has_tag(tag))
    }

    /// 若 `self` 显式包含 `other` 中的全部显式标签，则返回 `true`。
    ///
    /// 当 `other` 为空时返回 `true`。
    #[inline]
    pub fn has_all_exact(&self, other: &GameplayTagContainer) -> bool {
        other
            .explicit_tags
            .iter()
            .all(|&tag| self.has_tag_exact(tag))
    }

    /// 清空容器中的所有显式与隐式标签。
    pub fn clear(&mut self) {
        if !self.explicit_tags.is_empty() || !self.parent_tags.is_empty() {
            self.explicit_tags.clear();
            self.parent_tags.clear();
            self.mark_mutated();
        }
    }

    /// [`Self::clear`] 的别名，与 UE 命名保持一致。
    #[inline]
    pub fn reset(&mut self) {
        self.clear();
    }

    fn add_parent_tags(&mut self, tag: GameplayTag, registry: &GameplayTagRegistry) {
        for &parent in registry.parents(tag) {
            if let Err(pos) = self.parent_tags.binary_search(&parent) {
                self.parent_tags.insert(pos, parent);
            }
        }
    }

    #[inline]
    fn mark_mutated(&mut self) {
        self.mutation_version = self.mutation_version.wrapping_add(1);
    }
}

impl<'a> IntoIterator for &'a GameplayTagContainer {
    type Item = &'a GameplayTag;
    type IntoIter = slice::Iter<'a, GameplayTag>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
