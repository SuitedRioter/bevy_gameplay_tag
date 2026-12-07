# Bevy Gameplay Tag

A lightweight, hierarchical gameplay tag system for the Bevy game engine, inspired by Unreal Engine's Gameplay Tags.

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Bevy](https://img.shields.io/badge/Bevy-0.20.1-blue)](https://bevyengine.org)

[English](README.md) | [简体中文](README_zh.md)

## Features

- **Compact 4-byte handles**: `GameplayTag(NonZeroU32)` with niche optimization (`Option<GameplayTag>` is also 4 bytes) — fast `Copy`, `Eq`, `Ord`, and `Hash`.
- **World-scoped registry**: `GameplayTagRegistry` is a Bevy `Resource` (no global static singletons), ensuring complete isolation across multiple `World` instances and parallel tests.
- **Zero-registry-borrow read queries**: `GameplayTagContainer` pre-expands implicit parent tags on write, so `has_tag`, `has_any`, `has_all`, `GameplayTagQuery`, and `GameplayTagRequirements` run purely on `Query<&GameplayTags>`.
- **Reference-counted tags & RAII batches**: `GameplayTagCountContainer` tracks explicit and aggregated ancestor counts with effective-delta clamping and `TagCountBatch` deferred parent rebuilds.
- **Dual ECS event channels**:
  - Immediate reactive `EntityEvent`s: `GameplayTagCountChanged`, `GameplayTagAdded`, `GameplayTagRemoved`
  - Frame-buffered `Message`: `GameplayTagChangeMessage` (for pull-based `MessageReader`)
- **Algebraic boolean queries**: `GameplayTagQueryExpr` / `GameplayTagQuery` prevent invalid mixed expressions or cyclic graphs at compile time and support fast in-place tag replacement.
- **Typed tag macro & data-driven JSON loader**: `define_gameplay_tags!` generates a `Resource` + `FromWorld` struct of registered handles, and optional JSON loading supports `name`/`desc`, `Name`/`Desc`, `tagName`/`description`, and `tag_name`/`description`.
- **Zero rendering coupling**: Depends only on `bevy_app`, `bevy_ecs`, and `log` (with optional `serde`, `serde_json`, and `bevy_reflect`).

## Feature Flags

| Feature | Default | Description |
| --- | --- | --- |
| `json` | **Yes** | Enables `serde` and `serde_json` helpers (`load_from_json_str`, `load_from_json_file`, `register_gameplay_tags_from_json`, `register_gameplay_tags_from_json_file`). |
| `serde` | Via `json` | Enables `Serialize` / `Deserialize` for `GameplayTagName` and `GameplayTagTableRow`. |
| `reflect` | No | Derives and registers `bevy_reflect::Reflect` for all core tag types, components, and events. |

## Quick Start

Add `bevy_gameplay_tag` to your `Cargo.toml`:

```toml
[dependencies]
bevy_gameplay_tag = "0.4.0"
bevy = "0.20.1"
```

Define strongly-typed tags with `define_gameplay_tags!`, attach `GameplayTags` to entities, mutate through `EntityCommands`, and react with Bevy observers:

```rust
use bevy::prelude::*;
use bevy_gameplay_tag::prelude::*;

define_gameplay_tags! {
    pub struct CombatTags {
        pub status: "Status",
        pub status_burn: "Status.Debuff.Burn" => "Periodic fire damage",
        pub status_freeze: "Status.Debuff.Freeze" => "Unable to act",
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
    info!("Entity {} gained tag: {name}", on.entity);
}
```

## Loading Tags from JSON

`GameplayTagTableRow` accepts `name`/`desc`, `Name`/`Desc`, `tagName`/`description`, and `tag_name`/`description`:

```json
[
  { "name": "Status.Buff.Haste", "desc": "Movement speed increase" },
  { "tag_name": "Status.Debuff.Silence", "description": "Cannot cast abilities" }
]
```

Register them at app startup:

```rust
use bevy_app::App;
use bevy_gameplay_tag::prelude::*;

let mut app = App::new();
app.add_plugins(GameplayTagPlugin)
    .register_gameplay_tags_from_json_file("examples/tag_data.json");
```

Or validate and load fallibly via `GameplayTagRegistry::load_from_json_str` / `load_from_json_file`.

## Modifying & Observing Entity Tags

### Via `EntityCommands` (regular systems)

```rust
commands.entity(entity).add_gameplay_tag(tags.status_burn);
commands.entity(entity).remove_gameplay_tag(tags.status_burn);
commands.entity(entity).set_gameplay_tag_count(tags.status_haste, 3);
commands.entity(entity).clear_gameplay_tags();

// Atomic multi-step transaction (events fire after all changes commit)
commands
    .entity(entity)
    .apply_gameplay_tag_changes(move |counts, registry, changes| {
        let mut batch = counts.batch(registry, changes);
        batch.update_tag_count(tags.status_burn, -1);
        batch.update_tag_count(tags.status_haste, 1);
        batch.finish();
    });
```

### Via Synchronous `World` Helpers (exclusive systems / tests)

- `update_entity_tag_count(world, entity, tag, delta)`
- `update_entity_tag_counts(world, entity, &container, delta)`
- `set_entity_tag_count(world, entity, tag, new_count)`
- `notify_entity_tag_stack_change(world, entity, tag)`
- `clear_entity_gameplay_tags(world, entity)`
- `apply_entity_tag_changes(world, entity, |counts, registry, changes| { ... })`

### Read-Only Queries & Buffered Messages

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

## Queries & Requirements

```rust
use bevy_gameplay_tag::prelude::*;

let query = GameplayTagQuery::build(GameplayTagQueryExpr::all_expr([
    GameplayTagQueryExpr::all_tags([tags.status_haste]),
    GameplayTagQueryExpr::no_tags([tags.status_freeze]),
]))
.with_description("Hasted and not frozen");

let mut requirements = GameplayTagRequirements::new();
requirements.require_tags.add_tag(tags.status_haste, &registry);
requirements.ignore_tags.add_tag(tags.status_freeze, &registry);

let passes_query = owned_tags.matches_query(&query);
let meets_req = owned_tags.meets_requirements(&requirements);
```

## Example App

Run the interactive example (requires `reflect` for `WorldInspectorPlugin`):

```bash
cargo run --example example --features reflect
```

| Key | Action |
| --- | --- |
| Space | Add 1 stack of `Status.Damaged` to Player |
| B | Set `Buff.Strength` to 3 stacks |
| R | Remove 1 stack of `Buff.Strength` |
| C | Clear all tags on Player |
| I | Print current tag counts for all entities |

## Architecture

```text
src/
├── lib.rs              # Plugin entry point, prelude, and public re-exports
├── tag.rs              # 4-byte GameplayTag handle, GameplayTagName, and error types
├── registry.rs         # World-scoped GameplayTagRegistry and TagNode hierarchy
├── container.rs        # Ordered GameplayTagContainer with pre-expanded parent tags
├── count_container.rs  # Reference-counted container, TagCountChange, and RAII TagCountBatch
├── query.rs            # Algebraic GameplayTagQueryExpr and GameplayTagQuery
├── requirements.rs     # Standard require / ignore / query GameplayTagRequirements
├── loader.rs           # GameplayTagTableRow and optional JSON loading helpers
├── macros.rs           # define_gameplay_tags! declarative macro
└── ecs.rs              # GameplayTags component, EntityEvents, Message, Commands & App extensions
```

## Compatibility

| Bevy Version | Crate Version |
| --- | --- |
| 0.20.1 | 0.4.0 |
| 0.19.0 | 0.3.0 |

## License

Licensed under the MIT license ([LICENSE](LICENSE) or http://opensource.org/licenses/MIT).
