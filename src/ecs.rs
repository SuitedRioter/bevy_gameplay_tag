//! Bevy ECS 组件、响应式 `EntityEvent`、缓冲 `Message`、命令扩展及 `World` 辅助函数。

#[cfg(feature = "json")]
use std::path::Path;

use bevy_app::App;
#[cfg(feature = "reflect")]
use bevy_ecs::reflect::ReflectComponent;
use bevy_ecs::{
    component::Component,
    entity::Entity,
    event::EntityEvent,
    message::{Message, Messages},
    system::EntityCommands,
    world::{EntityWorldMut, World},
};
#[cfg(feature = "reflect")]
use bevy_reflect::Reflect;
use log::warn;

use crate::{
    GameplayTag, GameplayTagContainer, GameplayTagCountContainer, GameplayTagQuery,
    GameplayTagRegistry, GameplayTagRequirements, TagCountChange, TagRegisterError,
};

/// 存储实体引用计数 GameplayTag 的组件。
///
/// 只读查询（`has_tag`、`count`、`matches_query`、`meets_requirements` 等）
/// 可直接通过 `Query<&GameplayTags>` 执行，无需借用 [`GameplayTagRegistry`]。
///
/// 写操作应通过 [`GameplayTagEntityCommandsExt`]（用于使用 `Commands` 的常规系统）
/// 或同步 [`World`] 辅助函数（[`update_entity_tag_count`]、[`update_entity_tag_counts`]、
/// [`set_entity_tag_count`]、[`apply_entity_tag_changes`]）执行，以确保标签计数与事件通知
/// 始终保持原子同步。
#[derive(Component, Clone, Default, Debug)]
#[cfg_attr(feature = "reflect", derive(Reflect), reflect(Component))]
pub struct GameplayTags {
    counts: GameplayTagCountContainer,
}

impl GameplayTags {
    /// 创建一个空的 [`GameplayTags`] 组件。
    pub fn new() -> Self {
        Self::default()
    }

    /// 从已有的 [`GameplayTagCountContainer`] 创建 [`GameplayTags`] 组件。
    pub const fn from_counts(counts: GameplayTagCountContainer) -> Self {
        Self { counts }
    }

    /// 若实体当前不持有任何显式标签，则返回 `true`。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    /// 若实体匹配 `tag`（显式存在或通过后代标签匹配），则返回 `true`。
    #[inline]
    pub fn has_tag(&self, tag: GameplayTag) -> bool {
        self.counts.has_tag(tag)
    }

    /// 若 `tag` 显式存在于当前实体上，则返回 `true`。
    #[inline]
    pub fn has_tag_exact(&self, tag: GameplayTag) -> bool {
        self.counts.has_tag_exact(tag)
    }

    /// 若实体匹配 `container` 中的所有显式标签，则返回 `true`。
    #[inline]
    pub fn has_all(&self, container: &GameplayTagContainer) -> bool {
        self.counts.has_all(container)
    }

    /// 若实体匹配 `container` 中的任意显式标签，则返回 `true`。
    #[inline]
    pub fn has_any(&self, container: &GameplayTagContainer) -> bool {
        self.counts.has_any(container)
    }

    /// 返回 `tag` 的聚合计数（包含后代标签）。
    #[inline]
    pub fn count(&self, tag: GameplayTag) -> u32 {
        self.counts.count(tag)
    }

    /// 返回 `tag` 的显式计数（不包含后代标签）。
    #[inline]
    pub fn explicit_count(&self, tag: GameplayTag) -> u32 {
        self.counts.explicit_count(tag)
    }

    /// 返回同步维护的显式/父标签 [`GameplayTagContainer`]。
    #[inline]
    pub fn explicit_tags(&self) -> &GameplayTagContainer {
        self.counts.explicit_tags()
    }

    /// 针对该实体持有的标签求值 `query`。
    #[inline]
    pub fn matches_query(&self, query: &GameplayTagQuery) -> bool {
        self.counts.matches_query(query)
    }

    /// 针对该实体持有的标签校验 `requirements`。
    #[inline]
    pub fn meets_requirements(&self, requirements: &GameplayTagRequirements) -> bool {
        self.counts.meets_requirements(requirements)
    }

    /// 返回底层 [`GameplayTagCountContainer`] 的只读引用。
    #[inline]
    pub fn counts(&self) -> &GameplayTagCountContainer {
        &self.counts
    }

    /// 底层 [`GameplayTagCountContainer`] 的低级可变访问接口。
    ///
    /// 直接通过该方法修改计数会绕过自动事件与消息分发。
    /// 除非手动调用 [`dispatch_tag_changes`]，否则请优先使用
    /// [`GameplayTagEntityCommandsExt`] 或 [`apply_entity_tag_changes`]。
    #[inline]
    pub fn counts_mut_unchecked(&mut self) -> &mut GameplayTagCountContainer {
        &mut self.counts
    }
}

/// 当任意标签（含祖先标签）的计数发生变更或收到层数通知时触发的响应式 [`EntityEvent`]。
///
/// 对应 UE 中的 `EGameplayTagEventType::AnyCountChange`。
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagCountChanged {
    /// [`GameplayTags`] 发生变更的目标实体。
    pub entity: Entity,
    /// 受本次变更影响的标签（显式标签或祖先标签）。
    pub tag: GameplayTag,
    /// 变更前的聚合计数。
    pub old_count: u32,
    /// 变更后的聚合计数。
    pub new_count: u32,
}

impl GameplayTagCountChanged {
    /// 若标签跨越了 `0 <-> >0` 存在性边界，则返回 `true`。
    #[inline]
    pub const fn is_significant(self) -> bool {
        (self.old_count > 0) != (self.new_count > 0)
    }

    /// 若标签从 `0` 变为 `> 0`，则返回 `true`。
    #[inline]
    pub const fn is_added(self) -> bool {
        self.old_count == 0 && self.new_count > 0
    }

    /// 若标签从 `> 0` 变为 `0`，则返回 `true`。
    #[inline]
    pub const fn is_removed(self) -> bool {
        self.old_count > 0 && self.new_count == 0
    }

    /// 若该事件来自 `notify_stack_count_change`，则返回 `true`。
    #[inline]
    pub const fn is_stack_notification(self) -> bool {
        self.old_count == self.new_count
    }
}

/// 当实体上某个标签从 `0` 变为 `> 0` 时触发的响应式 [`EntityEvent`]。
///
/// 对应 `EGameplayTagEventType::NewOrRemoved` 的“新增”分支。
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagAdded {
    /// 获得该标签的目标实体。
    pub entity: Entity,
    /// 变为存在状态的标签（显式标签或祖先标签）。
    pub tag: GameplayTag,
}

/// 当实体上某个标签从 `> 0` 变为 `0` 时触发的响应式 [`EntityEvent`]。
///
/// 对应 `EGameplayTagEventType::NewOrRemoved` 的“移除”分支。
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagRemoved {
    /// 失去该标签的目标实体。
    pub entity: Entity,
    /// 变为不存在状态的标签（显式标签或祖先标签）。
    pub tag: GameplayTag,
}

/// 每次提交 [`TagCountChange`] 时写入的缓冲 [`Message`]，支持通过
/// `MessageReader<GameplayTagChangeMessage>` 进行拉取式批量处理。
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "reflect", derive(Reflect))]
pub struct GameplayTagChangeMessage {
    /// [`GameplayTags`] 发生变更的实体。
    pub entity: Entity,
    /// 已提交的标签计数变更记录。
    pub change: TagCountChange,
}

/// 将已提交的 [`TagCountChange`] 切片同时作为缓冲 [`GameplayTagChangeMessage`] 和
/// 即时响应式 [`EntityEvent`] 进行分发。
///
/// 观察者会在所有状态变更已提交且借用已释放之后执行。
pub fn dispatch_tag_changes(world: &mut World, entity: Entity, changes: &[TagCountChange]) {
    if changes.is_empty() {
        return;
    }

    if let Some(mut messages) = world.get_resource_mut::<Messages<GameplayTagChangeMessage>>() {
        for &change in changes {
            messages.write(GameplayTagChangeMessage { entity, change });
        }
    }

    for &change in changes {
        world.trigger(GameplayTagCountChanged {
            entity,
            tag: change.tag,
            old_count: change.old_count,
            new_count: change.new_count,
        });

        if change.is_added() {
            world.trigger(GameplayTagAdded {
                entity,
                tag: change.tag,
            });
        } else if change.is_removed() {
            world.trigger(GameplayTagRemoved {
                entity,
                tag: change.tag,
            });
        }
    }

    // 立即冲刷观察者中排队的 Commands，确保同步写入接口触发的联动观察者在调用返回前即生效。
    world.flush();
}

/// 在 `entity` 上同步执行一次标签变更事务，先提交所有修改，再分发
/// [`GameplayTagChangeMessage`] 与 [`EntityEvent`] 通知。
///
/// 若任意标签或祖先跨越了 `0 <-> >0` 存在性边界，则返回 `true`。
pub fn apply_entity_tag_changes<F>(world: &mut World, entity: Entity, mutate: F) -> bool
where
    F: FnOnce(&mut GameplayTagCountContainer, &GameplayTagRegistry, &mut Vec<TagCountChange>),
{
    if !world.contains_resource::<GameplayTagRegistry>() {
        warn!("GameplayTagRegistry resource is not initialized; skipping tag update on {entity}.");
        return false;
    }

    let changes =
        world.resource_scope::<GameplayTagRegistry, Vec<TagCountChange>>(|world, registry| {
            let mut changes = Vec::new();
            let Ok(mut entity_mut) = world.get_entity_mut(entity) else {
                return changes;
            };
            let Some(mut tags) = entity_mut.get_mut::<GameplayTags>() else {
                warn!(
                    "Entity {entity} does not have a GameplayTags component; skipping tag update."
                );
                return changes;
            };
            mutate(&mut tags.counts, &registry, &mut changes);
            changes
        });

    let significant = changes.iter().any(|c| c.is_significant());
    dispatch_tag_changes(world, entity, &changes);
    significant
}

/// 同步更新 `entity` 上单个标签的计数，并触发所有对应事件。
pub fn update_entity_tag_count(
    world: &mut World,
    entity: Entity,
    tag: GameplayTag,
    count_delta: i32,
) -> bool {
    apply_entity_tag_changes(world, entity, |counts, registry, changes| {
        counts.update_tag_count(tag, count_delta, registry, changes);
    })
}

/// 在单个批次中同步按 `count_delta` 更新 `entity` 上 `tags` 内的所有显式标签，
/// 并在批次提交后触发所有对应事件。
pub fn update_entity_tag_counts(
    world: &mut World,
    entity: Entity,
    tags: &GameplayTagContainer,
    count_delta: i32,
) -> bool {
    apply_entity_tag_changes(world, entity, |counts, registry, changes| {
        counts.update_tag_counts(tags, count_delta, registry, changes);
    })
}

/// 同步将 `entity` 上 `tag` 的显式计数设置为 `new_count` 并触发事件。
pub fn set_entity_tag_count(
    world: &mut World,
    entity: Entity,
    tag: GameplayTag,
    new_count: u32,
) -> bool {
    apply_entity_tag_changes(world, entity, |counts, registry, changes| {
        counts.set_tag_count(tag, new_count, registry, changes);
    })
}

/// 在 `entity` 上同步沿 `tag` 的直接父链发送层数变更通知。
pub fn notify_entity_tag_stack_change(world: &mut World, entity: Entity, tag: GameplayTag) {
    apply_entity_tag_changes(world, entity, |counts, registry, changes| {
        counts.notify_stack_count_change(tag, registry, changes);
    });
}

/// 同步清空 `entity` 上的所有标签，并为每个活跃标签触发移除事件。
pub fn clear_entity_gameplay_tags(world: &mut World, entity: Entity) -> bool {
    apply_entity_tag_changes(world, entity, |counts, _registry, changes| {
        counts.clear_with_changes(changes);
    })
}

/// 面向 [`EntityCommands`] 的便捷扩展，用于在命令刷新时原子修改 [`GameplayTags`]
/// 并分发对应的全部事件。
pub trait GameplayTagEntityCommandsExt {
    /// 将 `tag` 的显式计数加 `1`。
    fn add_gameplay_tag(&mut self, tag: GameplayTag) -> &mut Self;

    /// 将 `tag` 的显式计数减 `1`。
    fn remove_gameplay_tag(&mut self, tag: GameplayTag) -> &mut Self;

    /// 按 `count_delta` 更新 `tag` 的显式计数。
    fn update_gameplay_tag_count(&mut self, tag: GameplayTag, count_delta: i32) -> &mut Self;

    /// 批量按 `count_delta` 更新 `tags` 中的所有显式标签。
    fn update_gameplay_tag_counts(
        &mut self,
        tags: GameplayTagContainer,
        count_delta: i32,
    ) -> &mut Self;

    /// 将 `tag` 的显式计数设置为 `new_count`。
    fn set_gameplay_tag_count(&mut self, tag: GameplayTag, new_count: u32) -> &mut Self;

    /// 沿 `tag` 的直接父链发送层数变更通知。
    fn notify_gameplay_tag_stack_change(&mut self, tag: GameplayTag) -> &mut Self;

    /// 清空实体上的所有标签并分发移除通知。
    fn clear_gameplay_tags(&mut self) -> &mut Self;

    /// 在命令刷新时，于该实体上原子执行自定义多步标签事务。
    fn apply_gameplay_tag_changes<F>(&mut self, mutate: F) -> &mut Self
    where
        F: FnOnce(&mut GameplayTagCountContainer, &GameplayTagRegistry, &mut Vec<TagCountChange>)
            + Send
            + 'static;
}

impl GameplayTagEntityCommandsExt for EntityCommands<'_> {
    fn add_gameplay_tag(&mut self, tag: GameplayTag) -> &mut Self {
        self.update_gameplay_tag_count(tag, 1)
    }

    fn remove_gameplay_tag(&mut self, tag: GameplayTag) -> &mut Self {
        self.update_gameplay_tag_count(tag, -1)
    }

    fn update_gameplay_tag_count(&mut self, tag: GameplayTag, count_delta: i32) -> &mut Self {
        self.queue(move |mut entity_world: EntityWorldMut| {
            let entity = entity_world.id();
            entity_world.world_scope(|world| {
                update_entity_tag_count(world, entity, tag, count_delta);
            });
        })
    }

    fn update_gameplay_tag_counts(
        &mut self,
        tags: GameplayTagContainer,
        count_delta: i32,
    ) -> &mut Self {
        self.queue(move |mut entity_world: EntityWorldMut| {
            let entity = entity_world.id();
            entity_world.world_scope(|world| {
                update_entity_tag_counts(world, entity, &tags, count_delta);
            });
        })
    }

    fn set_gameplay_tag_count(&mut self, tag: GameplayTag, new_count: u32) -> &mut Self {
        self.queue(move |mut entity_world: EntityWorldMut| {
            let entity = entity_world.id();
            entity_world.world_scope(|world| {
                set_entity_tag_count(world, entity, tag, new_count);
            });
        })
    }

    fn notify_gameplay_tag_stack_change(&mut self, tag: GameplayTag) -> &mut Self {
        self.queue(move |mut entity_world: EntityWorldMut| {
            let entity = entity_world.id();
            entity_world.world_scope(|world| {
                notify_entity_tag_stack_change(world, entity, tag);
            });
        })
    }

    fn clear_gameplay_tags(&mut self) -> &mut Self {
        self.queue(|mut entity_world: EntityWorldMut| {
            let entity = entity_world.id();
            entity_world.world_scope(|world| {
                clear_entity_gameplay_tags(world, entity);
            });
        })
    }

    fn apply_gameplay_tag_changes<F>(&mut self, mutate: F) -> &mut Self
    where
        F: FnOnce(&mut GameplayTagCountContainer, &GameplayTagRegistry, &mut Vec<TagCountChange>)
            + Send
            + 'static,
    {
        self.queue(move |mut entity_world: EntityWorldMut| {
            let entity = entity_world.id();
            entity_world.world_scope(|world| {
                apply_entity_tag_changes(world, entity, mutate);
            });
        })
    }
}

/// 面向 [`App`] 的便捷扩展方法，用于在初始化阶段注册 GameplayTag。
pub trait GameplayTagAppExt {
    /// 向 [`GameplayTagRegistry`] 注册单个 GameplayTag（必要时自动初始化资源）。
    ///
    /// # Panics
    /// 若 `name` 无效（为空或包含空的点分段）则会 panic。
    fn register_gameplay_tag(&mut self, name: &str) -> &mut Self;

    /// [`Self::register_gameplay_tag`] 的可失败版本。
    fn try_register_gameplay_tag(&mut self, name: &str) -> Result<GameplayTag, TagRegisterError>;

    /// 向 [`GameplayTagRegistry`] 注册多个 GameplayTag 名称。
    ///
    /// # Panics
    /// 若任意标签名称无效则会 panic。
    fn register_gameplay_tags<I, S>(&mut self, names: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>;

    /// 从 JSON 数组字符串（[`crate::GameplayTagTableRow`] 格式）注册所有标签。
    ///
    /// # Panics
    /// 若 JSON 格式错误或包含无效标签名称则会 panic。
    #[cfg(feature = "json")]
    fn register_gameplay_tags_from_json(&mut self, json: &str) -> &mut Self;

    /// 从磁盘 JSON 标签表文件注册所有标签。
    ///
    /// # Panics
    /// 若读取文件失败、JSON 格式错误或包含无效标签名称则会 panic。
    #[cfg(feature = "json")]
    fn register_gameplay_tags_from_json_file(&mut self, path: impl AsRef<Path>) -> &mut Self;
}

impl GameplayTagAppExt for App {
    fn register_gameplay_tag(&mut self, name: &str) -> &mut Self {
        self.try_register_gameplay_tag(name)
            .unwrap_or_else(|err| panic!("Invalid GameplayTag '{name}': {err}"));
        self
    }

    fn try_register_gameplay_tag(&mut self, name: &str) -> Result<GameplayTag, TagRegisterError> {
        let mut registry = self
            .world_mut()
            .get_resource_or_init::<GameplayTagRegistry>();
        registry.register(name)
    }

    fn register_gameplay_tags<I, S>(&mut self, names: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut registry = self
            .world_mut()
            .get_resource_or_init::<GameplayTagRegistry>();
        for name in names {
            let name_str = name.as_ref();
            registry
                .register(name_str)
                .unwrap_or_else(|err| panic!("Invalid GameplayTag '{name_str}': {err}"));
        }
        self
    }

    #[cfg(feature = "json")]
    fn register_gameplay_tags_from_json(&mut self, json: &str) -> &mut Self {
        let mut registry = self
            .world_mut()
            .get_resource_or_init::<GameplayTagRegistry>();
        registry
            .load_from_json_str(json)
            .unwrap_or_else(|err| panic!("Failed to register gameplay tags from JSON: {err}"));
        self
    }

    #[cfg(feature = "json")]
    fn register_gameplay_tags_from_json_file(&mut self, path: impl AsRef<Path>) -> &mut Self {
        let path_ref = path.as_ref();
        let mut registry = self
            .world_mut()
            .get_resource_or_init::<GameplayTagRegistry>();
        registry
            .load_from_json_file(path_ref)
            .unwrap_or_else(|err| {
                panic!(
                    "Failed to register gameplay tags from JSON file '{}': {err}",
                    path_ref.display()
                )
            });
        self
    }
}
