# Bevy Gameplay Tag

一个面向 Bevy 游戏引擎的轻量级层级 GameplayTag 系统，设计灵感来源于虚幻引擎（Unreal Engine）的 Gameplay Tags。

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Bevy](https://img.shields.io/badge/Bevy-0.20.1-blue)](https://bevyengine.org)

[English](README.md) | [简体中文](README_zh.md)

## 核心特性

- **4 字节紧凑句柄**：`GameplayTag(NonZeroU32)` 具备空位优化（`Option<GameplayTag>` 同样仅占 4 字节），支持廉价 `Copy`、`Eq`、`Ord` 与 `Hash`。
- **World 作用域注册表**：`GameplayTagRegistry` 作为 Bevy `Resource` 存储（无全局静态单例），天然支持多 `World` 实例与并行测试完全隔离。
- **零注册表借用的只读查询**：`GameplayTagContainer` 在写入时预展开隐式父标签，只读查询（`has_tag`、`has_any`、`has_all`、`GameplayTagQuery`、`GameplayTagRequirements`）可直接通过 `Query<&GameplayTags>` 完成。
- **引用计数与 RAII 批量事务**：`GameplayTagCountContainer` 支持多来源叠层、祖先计数传播、有效差值钳制（防止过度扣减破坏同级标签），并通过 `TagCountBatch` 在批量修改结束或析构时统一重建父标签。
- **双事件通道**：
  - 即时响应式 `EntityEvent`：`GameplayTagCountChanged`、`GameplayTagAdded`、`GameplayTagRemoved`
  - 帧缓冲 `Message`：`GameplayTagChangeMessage`（支持 `MessageReader` 拉取式批量处理）
- **代数布尔表达式查询**：`GameplayTagQueryExpr` / `GameplayTagQuery` 在编译期杜绝非法混合节点和循环图，并支持原地快速替换标签槽位。
- **强类型声明宏与 JSON 加载器**：`define_gameplay_tags!` 生成实现 `Resource + FromWorld` 的强类型句柄集合；可选 JSON 加载器兼容 `name`/`desc`、`Name`/`Desc`、`tagName`/`description` 与 `tag_name`/`description`。
- **零渲染强绑定**：核心仅依赖 `bevy_app`、`bevy_ecs` 与 `log`（`serde`、`serde_json`、`bevy_reflect` 均为可选），适用于 2D、3D 与无头逻辑服务。

## Feature Flags

| Feature | 默认开启 | 说明 |
| --- | --- | --- |
| `json` | **是** | 启用 `serde` 与 `serde_json` 加载能力（`load_from_json_str`、`load_from_json_file`、`register_gameplay_tags_from_json`、`register_gameplay_tags_from_json_file`）。 |
| `serde` | 经由 `json` | 为 `GameplayTagName` 与 `GameplayTagTableRow` 启用序列化/反序列化。 |
| `reflect` | 否 | 为核心标签类型、组件与事件派生并注册 `bevy_reflect::Reflect`。 |

## 快速开始

在 `Cargo.toml` 中添加依赖：

```toml
[dependencies]
bevy_gameplay_tag = "0.4.0"
bevy = "0.20.1"
```

使用 `define_gameplay_tags!` 定义强类型标签句柄，给实体挂载 `GameplayTags`，通过 `EntityCommands` 原子更新并通过观察者响应变化：

```rust
use bevy::prelude::*;
use bevy_gameplay_tag::prelude::*;

define_gameplay_tags! {
    pub struct CombatTags {
        pub status: "Status",
        pub status_burn: "Status.Debuff.Burn" => "持续火焰伤害",
        pub status_freeze: "Status.Debuff.Freeze" => "无法行动",
        pub status_haste: "Status.Buff.Haste",
    }
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(GameplayTagPlugin)
        .init_resource::<CombatTags>()
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands, tags: Res<CombatTags>) {
    let hero = commands.spawn(GameplayTags::new()).id();
    commands.entity(hero).observe(on_tag_added);
    commands.entity(hero).add_gameplay_tag(tags.status_burn);
}

fn on_tag_added(on: On<GameplayTagAdded>, registry: Res<GameplayTagRegistry>) {
    let name = registry.name(on.tag).unwrap_or("<unknown>");
    info!("实体 {} 获得标签: {name}", on.entity);
}
```

## 从 JSON 加载标签

`GameplayTagTableRow` 兼容 `name`/`desc`、`Name`/`Desc`、`tagName`/`description` 以及 `tag_name`/`description`：

```json
[
  { "name": "Status.Buff.Haste", "desc": "移动速度提升" },
  { "tag_name": "Status.Debuff.Silence", "description": "无法释放技能" }
]
```

在 App 启动时注册：

```rust
use bevy_app::App;
use bevy_gameplay_tag::prelude::*;

let mut app = App::new();
app.add_plugins(GameplayTagPlugin)
    .register_gameplay_tags_from_json_file("examples/tag_data.json");
```

如需显式处理错误，可直接调用 `GameplayTagRegistry::load_from_json_str` 或 `load_from_json_file`。

## 修改与监听实体标签

### 使用 `EntityCommands`（常规系统）

```rust
commands.entity(entity).add_gameplay_tag(tags.status_burn);
commands.entity(entity).remove_gameplay_tag(tags.status_burn);
commands.entity(entity).set_gameplay_tag_count(tags.status_haste, 3);
commands.entity(entity).clear_gameplay_tags();

// 原子多步事务（所有变更提交完成后再统一分发事件）
commands
    .entity(entity)
    .apply_gameplay_tag_changes(move |counts, registry, changes| {
        let mut batch = counts.batch(registry, changes);
        batch.update_tag_count(tags.status_burn, -1);
        batch.update_tag_count(tags.status_haste, 1);
        batch.finish();
    });
```

### 使用同步 `World` 辅助函数（独占系统 / 测试）

- `update_entity_tag_count(world, entity, tag, delta)`
- `update_entity_tag_counts(world, entity, &container, delta)`
- `set_entity_tag_count(world, entity, tag, new_count)`
- `notify_entity_tag_stack_change(world, entity, tag)`
- `clear_entity_gameplay_tags(world, entity)`
- `apply_entity_tag_changes(world, entity, |counts, registry, changes| { ... })`

### 只读查询与缓冲消息

```rust
fn check_status(
    query: Query<&GameplayTags>,
    tags: Res<CombatTags>,
    mut reader: MessageReader<GameplayTagChangeMessage>,
) {
    for owned in &query {
        if owned.has_tag(tags.status) {
            let stacks = owned.count(tags.status_burn);
            let _ = stacks;
        }
    }

    for msg in reader.read() {
        let _ = (msg.entity, msg.change);
    }
}
```

## 查询与条件校验

```rust
use bevy_gameplay_tag::prelude::*;

let query = GameplayTagQuery::build(GameplayTagQueryExpr::all_expr([
    GameplayTagQueryExpr::all_tags([tags.status_haste]),
    GameplayTagQueryExpr::no_tags([tags.status_freeze]),
]))
.with_description("处于加速且未被冰冻");

let mut requirements = GameplayTagRequirements::new();
requirements.require_tags.add_tag(tags.status_haste, &registry);
requirements.ignore_tags.add_tag(tags.status_freeze, &registry);

let passes_query = owned_tags.matches_query(&query);
let meets_req = owned_tags.meets_requirements(&requirements);
```

## 示例程序

运行交互式示例（启用 `reflect` 特性以便 `WorldInspectorPlugin` 检查组件）：

```bash
cargo run --example example --features reflect
```

| 按键 | 行为 |
| --- | --- |
| Space | 给 Player 增加 1 层 `Status.Damaged` |
| B | 将 `Buff.Strength` 设为 3 层 |
| R | 移除 1 层 `Buff.Strength` |
| C | 清空 Player 的所有标签 |
| I | 打印所有实体当前标签计数 |

## 架构概览

```text
src/
├── lib.rs              # 插件入口、prelude 与公共导出
├── tag.rs              # 4 字节 GameplayTag 句柄、GameplayTagName 与错误类型
├── registry.rs         # World 作用域 GameplayTagRegistry 与 TagNode 层级树
├── container.rs        # 预展开父标签的有序 GameplayTagContainer
├── count_container.rs  # 引用计数容器、TagCountChange 与 RAII TagCountBatch
├── query.rs            # 代数布尔表达式 GameplayTagQueryExpr 与 GameplayTagQuery
├── requirements.rs     # 标准 require / ignore / query 组合条件
├── loader.rs           # GameplayTagTableRow 与可选 JSON 加载辅助方法
├── macros.rs           # define_gameplay_tags! 强类型标签宏
└── ecs.rs              # GameplayTags 组件、EntityEvent、Message、Commands 与 App 扩展
```

## 兼容性

| Bevy 版本 | Crate 版本 |
| --- | --- |
| 0.20.1 | 0.4.0 |
| 0.19.0 | 0.3.0 |

## 许可证

本项目采用 MIT 许可证（[LICENSE](LICENSE) 或 http://opensource.org/licenses/MIT）。
