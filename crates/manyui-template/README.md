<!--
SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
SPDX-License-Identifier: MIT
-->

# manyui-template

Document templates in TOML (MUI-066). A template describes a screen's
structure once, in a file a person can read and review: its title, groups,
labels, choices and marks. The host fills in the values that change at run
time and gets an ordinary `manyui-document/1` document, checked by
`manyui-core` as every document is. Renderers never read a template.

```toml
format = "manyui-template/1"
screen_id = "disk"
title = { param = "title" }
ok = true
back = true

[[widget]]
type = "group"
id = "main"
label = ""

[[widget]]
in = "main"
type = "table"
id = "disks"
columns = [{ header = "Model", align = "start" }]
rows = { param = "disks" }
literal_columns = [0]

[[footer]]
type = "warning"
id = "erase"
text = { param = "erase_warning" }
```

```rust
let template = Template::embedded(include_str!("disk.toml"))?;
let document = template.fill(
    &Values::new()
        .text("title", "Installation disk")
        .json("disks", rows)
        .text("erase_warning", warning)
        .revision(revision),
)?;
```

- `format` comes first. The keys are those of `manyui-document/1`.
  Widgets are flat `[[widget]]` tables naming their group with `in`,
  depth first; footer widgets are `[[footer]]` tables, without groups,
  collections or controls.
- `{ param = "name" }` stands for a value; its type is that of its key,
  and its value is within what the key takes (integer bounds, enumerated
  names). A table holding only `in` and `param` is a whole widget, and a
  group's `children = { param = "…" }` a list of widgets built in code;
  either goes at one place only. Inside a written value, only a column's
  `header` and `align`, a window's `offset` and `total`, a sort's `column`
  and `direction`, a field's `known` value and a filter option's `label`
  may be parameters; a link's target is a parameter whole or not at all.
- `id`, `type`, `in`, the marks (`literal`, `untrusted`,
  `literal_columns`, `untrusted_columns`) and `actions` are never
  parameters; a text entry's value and caret, and a secret entry's
  length, always are. No slot, no `revision`.
- `Template::load` and `Template::embedded` parse and check once;
  `Template::fill` fills many times without parsing again. Every parameter
  is filled; values are data, never template; errors name parameters,
  never values.
- Templates come from the product's own read-only data. Screens on the
  trust path are embedded and loaded with `Template::embedded`, which takes
  only `&'static str`.

## Known gaps

Some written values are checked only by `manyui-json` and `manyui-core`
when filling, so a wrong one loads and then makes every fill fail with
`TemplateError::Document`, naming the widget but no parameter:

- values written inside tiles, instrument traits, strokes and ranges (and
  other written values outside the checked paths, such as a link target
  written whole);
- two text entries in the footer, or a text entry and a secret entry
  there (core's footer rule, `entries-in-footer`).

Not in this version: message catalogues (`{ message = "…" }` is refused),
a compiled form, the `manyui-template check` command and the JSON Schema.

Depends on `manyui-core`, `manyui-json`, `serde_json` and `toml`. Never a
dependency of `manyui-core`, `manyui-cli` or `manyui-tui`. Licence: MIT.
