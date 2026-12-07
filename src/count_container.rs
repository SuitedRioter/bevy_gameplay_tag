//! 支持引用计数与批量事务的层级 GameplayTag 容器。

use std::collections::HashMap;

#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;
use log::warn;

use crate::{
    GameplayTag, GameplayTagContainer, GameplayTagQuery, GameplayTagRegistry,
    GameplayTagRequirements,
};

/// 由 [`GameplayTagCountContainer`] 产生的单条标签计数变更记录。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct TagCountChange {
    /// 计数发生变更或收到通知的标签（显式标签或祖先标签）。
    pub tag: GameplayTag,
    /// 本次更新前的聚合计数。
    pub old_count: u32,
    /// 本次更新后的聚合计数。
    pub new_count: u32,
}

impl TagCountChange {
    /// 若标签跨越了 `0 <-> >0` 存在性边界（`NewOrRemoved`），则返回 `true`。
    #[inline]
    pub const fn is_significant(self) -> bool {
        (self.old_count > 0) != (self.new_count > 0)
    }

    /// 若标签从不存在（`0`）变为存在（`> 0`），则返回 `true`。
    #[inline]
    pub const fn is_added(self) -> bool {
        self.old_count == 0 && self.new_count > 0
    }

    /// 若标签从存在（`> 0`）变为不存在（`0`），则返回 `true`。
    #[inline]
    pub const fn is_removed(self) -> bool {
        self.old_count > 0 && self.new_count == 0
    }

    /// 若该记录为不改变标签计数的层数通知，则返回 `true`。
    #[inline]
    pub const fn is_stack_notification(self) -> bool {
        self.old_count == self.new_count
    }
}

/// 纯数据结构的引用计数标签容器，支持多来源叠加与祖先计数传播。
///
/// 维护以下不变量：
/// - `explicit_tag_counts` 仅追踪显式添加的标签（归零时移除条目）。
/// - `tag_counts` 追踪每个标签及其祖先的聚合计数（归零时移除条目），
///   满足 `count(P) == sum(explicit_count(T) for T == P or T descends from P)`。
/// - `explicit_tags` 同步维护所有 `explicit_count > 0` 的标签及其隐式父标签。
///
/// 所有写操作都会先提交状态，再按从子到根顺序（`direct_parent_chain`）追加
/// [`TagCountChange`] 记录，确保下游观察者始终读取到批处理提交后的最终状态。
#[derive(Clone, Default, Debug)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagCountContainer {
    tag_counts: HashMap<GameplayTag, u32>,
    explicit_tag_counts: HashMap<GameplayTag, u32>,
    explicit_tags: GameplayTagContainer,
}

impl GameplayTagCountContainer {
    /// 创建一个空的计数容器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 若容器不含任何显式标签，则返回 `true`。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.explicit_tags.is_empty()
    }

    /// 若 `tag`（或其任意后代标签）的计数大于零，则返回 `true`。
    #[inline]
    pub fn has_tag(&self, tag: GameplayTag) -> bool {
        self.count(tag) > 0
    }

    /// 若 `tag` 的显式计数大于零，则返回 `true`。
    #[inline]
    pub fn has_tag_exact(&self, tag: GameplayTag) -> bool {
        self.explicit_count(tag) > 0
    }

    /// 若 `container` 中的所有显式标签均匹配（`count > 0`），则返回 `true`。
    ///
    /// 当 `container` 为空时返回 `true`。
    #[inline]
    pub fn has_all(&self, container: &GameplayTagContainer) -> bool {
        container
            .explicit_tags()
            .iter()
            .all(|&tag| self.has_tag(tag))
    }

    /// 若 `container` 中的任意显式标签匹配（`count > 0`），则返回 `true`。
    ///
    /// 当 `container` 为空时返回 `false`。
    #[inline]
    pub fn has_any(&self, container: &GameplayTagContainer) -> bool {
        container
            .explicit_tags()
            .iter()
            .any(|&tag| self.has_tag(tag))
    }

    /// 返回 `tag` 的聚合计数（包含后代标签）。
    #[inline]
    pub fn count(&self, tag: GameplayTag) -> u32 {
        self.tag_counts.get(&tag).copied().unwrap_or(0)
    }

    /// 返回 `tag` 的显式计数（不包含后代标签）。
    #[inline]
    pub fn explicit_count(&self, tag: GameplayTag) -> u32 {
        self.explicit_tag_counts.get(&tag).copied().unwrap_or(0)
    }

    /// 返回同步维护的显式/父标签 [`GameplayTagContainer`] 只读引用。
    #[inline]
    pub fn explicit_tags(&self) -> &GameplayTagContainer {
        &self.explicit_tags
    }

    /// 针对当前持有的标签求值 `query`。
    #[inline]
    pub fn matches_query(&self, query: &GameplayTagQuery) -> bool {
        query.matches(&self.explicit_tags)
    }

    /// 针对当前持有的标签校验 `requirements`。
    #[inline]
    pub fn meets_requirements(&self, requirements: &GameplayTagRequirements) -> bool {
        requirements.requirements_met(&self.explicit_tags)
    }

    /// 开启一个 RAII 批量事务，将 `fill_parent_tags` 延迟到结束或析构时统一执行。
    pub fn batch<'a>(
        &'a mut self,
        registry: &'a GameplayTagRegistry,
        changes: &'a mut Vec<TagCountChange>,
    ) -> TagCountBatch<'a> {
        TagCountBatch {
            container: self,
            registry,
            changes,
            needs_parent_rebuild: false,
            any_significant_change: false,
        }
    }

    /// 按 `count_delta` 更新单个标签的计数，并将有效增量传播至其祖先标签。
    ///
    /// 若 `tag` 或任意祖先跨越了 `0 <-> >0` 存在性边界，则返回 `true`。
    pub fn update_tag_count(
        &mut self,
        tag: GameplayTag,
        count_delta: i32,
        registry: &GameplayTagRegistry,
        out_changes: &mut Vec<TagCountChange>,
    ) -> bool {
        self.update_tag_count_i64(tag, i64::from(count_delta), false, registry, out_changes)
            .0
    }

    /// 在单个批次中按 `count_delta` 更新 `container` 内的所有显式标签，最多重建一次父标签。
    ///
    /// 若任意标签或祖先跨越了 `0 <-> >0` 存在性边界，则返回 `true`。
    pub fn update_tag_counts(
        &mut self,
        container: &GameplayTagContainer,
        count_delta: i32,
        registry: &GameplayTagRegistry,
        out_changes: &mut Vec<TagCountChange>,
    ) -> bool {
        if count_delta == 0 || container.is_empty() {
            return false;
        }
        let mut batch = self.batch(registry, out_changes);
        batch.update_tag_counts(container, count_delta);
        batch.finish()
    }

    /// 将 `tag` 的显式计数设置为 `new_count`，并将产生的增量传播至祖先标签。
    ///
    /// 若 `tag` 或任意祖先跨越了 `0 <-> >0` 存在性边界，则返回 `true`。
    pub fn set_tag_count(
        &mut self,
        tag: GameplayTag,
        new_count: u32,
        registry: &GameplayTagRegistry,
        out_changes: &mut Vec<TagCountChange>,
    ) -> bool {
        let existing = self.explicit_count(tag);
        let delta = i64::from(new_count) - i64::from(existing);
        if delta == 0 {
            return false;
        }
        self.update_tag_count_i64(tag, delta, false, registry, out_changes)
            .0
    }

    /// 沿 `tag` 的直接父链发送 `AnyCountChange` 风格的层数变更通知，但不修改标签计数。
    ///
    /// 对应 UE 中的 `NotifyStackCountChange`。
    pub fn notify_stack_count_change(
        &self,
        tag: GameplayTag,
        registry: &GameplayTagRegistry,
        out_changes: &mut Vec<TagCountChange>,
    ) {
        for &ancestor in registry.direct_parent_chain(tag) {
            let current = self.count(ancestor);
            out_changes.push(TagCountChange {
                tag: ancestor,
                old_count: current,
                new_count: current,
            });
        }
    }

    /// 重建内部 [`GameplayTagContainer`] 的隐式父标签。
    pub fn fill_parent_tags(&mut self, registry: &GameplayTagRegistry) {
        self.explicit_tags.fill_parent_tags(registry);
    }

    /// 清空所有标签计数，不产生变更记录。
    pub fn reset(&mut self) {
        self.tag_counts.clear();
        self.explicit_tag_counts.clear();
        self.explicit_tags.clear();
    }

    /// 清空所有标签计数，并为每个原先存在的标签记录移除变更。
    pub fn clear_with_changes(&mut self, out_changes: &mut Vec<TagCountChange>) -> bool {
        if self.tag_counts.is_empty() {
            return false;
        }
        let mut removed: Vec<(GameplayTag, u32)> = self.tag_counts.drain().collect();
        // 按标签 ID 保证确定性顺序。
        removed.sort_unstable_by_key(|&(tag, _)| tag);
        for (tag, old_count) in removed {
            if old_count > 0 {
                out_changes.push(TagCountChange {
                    tag,
                    old_count,
                    new_count: 0,
                });
            }
        }
        self.explicit_tag_counts.clear();
        self.explicit_tags.clear();
        true
    }

    /// 返回 `(significant_change, removed_explicit_tag)`。
    fn update_tag_count_i64(
        &mut self,
        tag: GameplayTag,
        count_delta: i64,
        defer_parent_removal: bool,
        registry: &GameplayTagRegistry,
        out_changes: &mut Vec<TagCountChange>,
    ) -> (bool, bool) {
        if count_delta == 0 {
            return (false, false);
        }

        let chain = registry.direct_parent_chain(tag);
        if chain.is_empty() {
            warn!(
                "Attempted to update unregistered or foreign {tag} in GameplayTagCountContainer."
            );
            return (false, false);
        }

        let old_explicit = self.explicit_count(tag);
        if old_explicit == 0 {
            if count_delta > 0 {
                self.explicit_tags.add_tag(tag, registry);
            } else {
                if self.explicit_tags.has_tag(tag) {
                    warn!(
                        "Cannot decrement '{}' because it is only present via child tags, not explicitly.",
                        registry.name(tag).unwrap_or("<unknown>")
                    );
                }
                return (false, false);
            }
        }

        let new_explicit = i64::from(old_explicit)
            .saturating_add(count_delta)
            .clamp(0, i64::from(u32::MAX)) as u32;
        let effective_delta = i64::from(new_explicit) - i64::from(old_explicit);
        if effective_delta == 0 {
            return (false, false);
        }

        let removed_explicit = if new_explicit == 0 {
            self.explicit_tag_counts.remove(&tag);
            if defer_parent_removal {
                self.explicit_tags.remove_tag_deferred(tag);
            } else {
                self.explicit_tags.remove_tag(tag, registry);
            }
            true
        } else {
            self.explicit_tag_counts.insert(tag, new_explicit);
            false
        };

        let mut significant_change = false;
        for &ancestor in chain {
            let old_count = self.count(ancestor);
            let new_count = i64::from(old_count)
                .saturating_add(effective_delta)
                .clamp(0, i64::from(u32::MAX)) as u32;

            if new_count == 0 {
                self.tag_counts.remove(&ancestor);
            } else {
                self.tag_counts.insert(ancestor, new_count);
            }

            let record = TagCountChange {
                tag: ancestor,
                old_count,
                new_count,
            };
            significant_change |= record.is_significant();
            out_changes.push(record);
        }

        (significant_change, removed_explicit)
    }
}

/// 针对 [`GameplayTagCountContainer`] 的 RAII 批量事务。
///
/// 在多次增删操作期间延迟 `fill_parent_tags`，并保证在 [`Self::finish`] 或 [`Drop`] 时
/// 自动重建父标签缓存。
pub struct TagCountBatch<'a> {
    container: &'a mut GameplayTagCountContainer,
    registry: &'a GameplayTagRegistry,
    changes: &'a mut Vec<TagCountChange>,
    needs_parent_rebuild: bool,
    any_significant_change: bool,
}

impl TagCountBatch<'_> {
    /// 在当前批量事务中更新单个标签的计数。
    pub fn update_tag_count(&mut self, tag: GameplayTag, count_delta: i32) -> bool {
        let (significant, removed_explicit) = self.container.update_tag_count_i64(
            tag,
            i64::from(count_delta),
            true,
            self.registry,
            self.changes,
        );
        self.needs_parent_rebuild |= removed_explicit;
        self.any_significant_change |= significant;
        significant
    }

    /// 在当前批量事务中按 `count_delta` 更新 `tags` 内的所有显式标签。
    pub fn update_tag_counts(&mut self, tags: &GameplayTagContainer, count_delta: i32) -> bool {
        if count_delta == 0 {
            return false;
        }
        let mut any = false;
        for &tag in tags.explicit_tags() {
            any |= self.update_tag_count(tag, count_delta);
        }
        any
    }

    /// 在当前批量事务中将 `tag` 的显式计数设置为 `new_count`。
    pub fn set_tag_count(&mut self, tag: GameplayTag, new_count: u32) -> bool {
        let existing = self.container.explicit_count(tag);
        let delta = i64::from(new_count) - i64::from(existing);
        if delta == 0 {
            return false;
        }
        let (significant, removed_explicit) =
            self.container
                .update_tag_count_i64(tag, delta, true, self.registry, self.changes);
        self.needs_parent_rebuild |= removed_explicit;
        self.any_significant_change |= significant;
        significant
    }

    /// 向批处理变更缓冲区写入 `tag` 及其祖先的层数变更通知。
    pub fn notify_stack_count_change(&mut self, tag: GameplayTag) {
        self.container
            .notify_stack_count_change(tag, self.registry, self.changes);
    }

    /// 结束批处理并在需要时统一重建一次父标签，返回是否发生过显著的 `0 <-> >0` 跃迁。
    pub fn finish(mut self) -> bool {
        if self.needs_parent_rebuild {
            self.container.explicit_tags.fill_parent_tags(self.registry);
            self.needs_parent_rebuild = false;
        }
        self.any_significant_change
    }
}

impl Drop for TagCountBatch<'_> {
    fn drop(&mut self) {
        if self.needs_parent_rebuild {
            self.container.explicit_tags.fill_parent_tags(self.registry);
            self.needs_parent_rebuild = false;
        }
    }
}
