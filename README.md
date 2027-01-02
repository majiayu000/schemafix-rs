# schemafix-rs

> **Stack note:** Focused Rust library/CLI for JSON Schema validation and repair; for syntax-only broken JSON repair, see [jsonrepair-rs](https://github.com/majiayu000/jsonrepair-rs).

把 LLM 的原始结构化输出按 JSON Schema **修复 → 纠正 → 校验**，返回可直接使用的值，或一段能回喂给模型重试的错误提示。

```
原始文本 → 提取（去掉说明文字/代码块）→ jsonrepair-rs（语法修复）→ schema 纠正（每条记为 Fix）→ jsonschema 校验 → Outcome
```

状态：v0.1，尚未发布到 crates.io。

## 库用法

```toml
[dependencies]
schemafix-rs = { path = "../schemafix-rs" }            # lib 名为 `schemafix`
# schemafix-rs = { path = "...", features = ["schemars"] }  # 需要 parse::<T>
```

```rust
use schemafix::{Fixer, FixOptions, Outcome};
use serde_json::json;

let schema = json!({
    "type": "object",
    "properties": {
        "days": { "type": "integer" },
        "unit": { "enum": ["celsius", "fahrenheit"] }
    },
    "required": ["days", "unit"]
});
let fixer = Fixer::new(&schema)?; // 编译一次，可复用

match fixer.fix(r#"{days: "3", unit: "Celsius"}"#) {
    Outcome::Valid { value } => { /* 原样通过 */ }
    Outcome::Fixed { value, fixes } => {
        // value == {"days": 3, "unit": "celsius"}
        for fix in &fixes { println!("{fix}"); } // 每条都有 path / kind / before / after
    }
    invalid @ Outcome::Invalid { .. } => {
        // 把这段文本放进下一轮 prompt，由调用方决定是否重试
        let hint = invalid.retry_hint().unwrap();
    }
}
```

`FixOptions`：

| 字段 | 默认 | 作用 |
|---|---|---|
| `fill_defaults` | `true` | `required` 缺失且该属性 schema 有 `default` 时补上 |
| `drop_additional_properties` | `false` | `additionalProperties: false` 时删除多余键 |
| `max_input_bytes` | `None` | 超长输入直接 `Invalid`，不解析 |

带类型（feature `schemars`，schema 由 `schemars` 生成）：

```rust
let (weather, fixes) = schemafix::parse::<Weather>(raw)?;
// 失败时 Err(FixError::Invalid(outcome))，outcome.retry_hint() 可用
```

## CLI

```bash
cargo run --bin schemafix -- --schema schema.json < llm_output.txt
```

可选参数：`--drop-additional`、`--no-defaults`、`--max-input-bytes <n>`、`--valid-only`、`--prefix-integers`、`--drop-invalid-items`、`--reject-duplicate-schema-keys`。
默认 stdout 输出解析后的 JSON，即使退出码为 2、JSON 仍不符合 schema；无法解析时不输出。
stderr 输出每条 Fix 及失败时的 retry hint。

如果把 stdout 交给下游程序，使用 `--valid-only` 可确保只输出符合 schema 的 JSON
（退出码 0 或 1）。退出码为 2 时 stdout 为空，stderr 和退出码不变。

默认只校验 `prefixItems`。对 2020-12（含默认草案）的固定元组，可用 `--prefix-integers`
或 `Fixer::new(&schema)?.with_prefix_integers()` 开启按位纠正。例如
`{"prefixItems":[{"type":"integer"},{"type":"string"}]}` 会把 `["7","03"]` 改为 `[7,"03"]`。
只处理已有的、直接声明 `type: integer`（可带标题等注解）的位置，复用无损整数转换规则。
支持沿普通对象属性和数组元素查找，不穿过引用、联合、条件或组合约束。先应用原有纠正，
再尝试这些位置；整个结果通过校验才保留新增改动和逐项审计记录。

### 可选：保留合格数组成员（有数据丢弃）

默认不删除无效数组成员。只有调用者明确允许丢弃时，才使用
`--drop-invalid-items --valid-only`，或新的 Rust API：

```rust
use schemafix::{Fixer, SalvageOutcome};
use serde_json::json;
let fixer = Fixer::new(&json!({"type":"array","items":{"type":"integer"}})).unwrap();
match fixer.fix_dropping_invalid_items(r#"[1,"N/A","2"]"#) {
    SalvageOutcome::Salvaged { value, fixes, removed } => {
        assert_eq!(value, json!([1, 2]));
        assert_eq!(removed[0].path.as_str(), "/1");
        assert_eq!(removed[0].before, json!("N/A"));
        // fixes 包含普通纠正，removed 包含原位置、原值、校验失败原因。
    }
    SalvageOutcome::Unchanged(outcome) => { /* 普通 Outcome，无删除 */ }
}
```

先执行普通纠正，不删除可纠正的成员。仅支持无重键的严格 JSON 输入、根数组或
根对象明确命名的直接数组属性（`type: array` 和同构 `items`）。限定默认或明确
2020-12 草案及普通类型、属性、单项约束；引用、其他方言、组合/条件、元组、
`contains`、正则及未知关键字不参与删除。不会用删除合格行来满足整体约束。
原位置不确定、某组全部不合格、或整个候选不通过原 schema 校验时，返回普通结果，
不产生删除记录。可选参数不保证修复所有不合规输入。

成功删除时 CLI 退出 1，stdout 仍是通过完整 schema 的 JSON；
stderr 除普通 Fix 外，每行 `removed <JSON>` 包含 `path`（RFC 6901 原始指针）、
`before`（普通纠正前的值）和 `errors`（纠正后、删除前的校验失败位置及原因）。
所有审计位置都是删除前的坐标，不能当成删除之后的下标。

默认情况下，schema 文件同一对象的重名键以后一个为准。加上 `--reject-duplicate-schema-keys` 后，
CLI 会先检查完整的 JSON 语法，再逐个对象比较解码后的键名。例如 `"type"` 和 `"\u0074ype"`
视为同一个键，不同对象中的同名键互不影响。发现重复时，在读取 stdin 前退出（码 3），
stderr 指出重复键，stdout 为空。此选项不检查 stdin，也不改变 Rust API。

| 退出码 | 含义 |
|---|---|
| 0 | 原样通过 |
| 1 | 修复后通过 |
| 2 | 仍不符合 schema（或文本无法解析为 JSON） |
| 3 | schema 文件读不到 / 不是 JSON / 启用重键检查时发现重复键 / 编译失败、stdin 读失败、stdout / stderr 写失败、参数错误 |

## 会做的纠正

| FixKind | 触发条件 | 不会做的情况 |
|---|---|---|
| `extract_json` | JSON 被说明文字或代码块包着：取第一个代码块的内容，否则取第一个括号配对完整的值（不闭合时取到末尾） | 文本本身就是 JSON |
| `syntax_repair` | 文本不是合法 JSON，jsonrepair-rs 能修 | — |
| `parse_stringified_json` | `type` 只要对象/数组，值却是内容为 JSON 的字符串 | schema 也接受 string；解析结果的类型不对 |
| `string_to_number` | `type` 含 `integer`/`number` 且不含 `string`；`"3.0"` 这类精确整数也可以给 `integer` | 小数给 `integer`；转换会丢精度（如 `"12345678901234567890123"`、`"1e30"`） |
| `number_to_string` | `type` 只允许 `string`，值是整数 | 浮点数（原来的写法已经丢失）；schema 也允许数字 |
| `string_to_boolean` | `type` 含 `boolean`，值为 `"true"`/`"false"`（ASCII 不区分大小写） | `"yes"`、`"1"` 等 |
| `string_to_null` | `type` 含 `null` 且不含 `string`，值恰为 `"null"` | schema 允许字符串时 |
| `enum_case` | 字符串忽略 ASCII 大小写后**唯一**匹配一个 enum 成员 | 匹配多个（如 `"Auto"`/`"AUTO"`） |
| `wrap_in_array` | `type` 含 `array`，值是非 null 的单值且不属于其它允许的类型 | `null`；值已是允许的其它类型 |
| `unwrap_singleton` | 声明了 `type` 但不含 `array`，值是单元素数组 | 多元素数组；schema 允许数组 |
| `fill_default` | 见 `fill_defaults` | 非 required 属性；没有 `default` |
| `drop_additional_property` | 见 `drop_additional_properties` | 有 `patternProperties` 时（不做正则判断） |

递归：`properties`、`items`（单 schema 形式）、本地 `$ref`（`#`、`#/$defs/...`、`#/definitions/...`，以及 2019-09 / 2020-12 草案同一资源内的静态 `$anchor`，如 `#Count`）、`allOf`（依次套用每个子 schema）。
本地 `$ref` 先解码 URI 片段，再解释 JSON Pointer 的 `~0` / `~1` 转义。例如，`#/$defs/caf%C3%A9%20budget` 指向 `$defs` 中名为 `café budget` 的子 schema（见[回归用例](tests/encoded_local_pointer.rs)）。
`anyOf`/`oneOf`：值已满足某个分支就不动；否则按顺序取第一个"纠正后能通过该分支校验"的分支；`oneOf` 还要求纠正后的值只匹配一个分支。

安全原则：输入一开始就通过校验时不做任何 schema 纠正；有歧义时保持原值，交给校验进入 `Invalid`。

## 限制

- 不调用 LLM、不做重试循环；只给 `retry_hint()`。
- 不支持远程 `$ref`（`jsonschema` 关闭了默认的 http/file 解析，含远程引用的 schema 在 `Fixer::new` 时报错）。
- `if/then/else`、元组形式 `items`、`patternProperties`、`dependentSchemas` 等关键字只参与校验，不参与纠正。
- 超出 i64/u64 的整数字符串不会转换（会拒绝，进入 `Invalid`）；要精确保留需要打开 serde_json 的 `arbitrary_precision`，目前没有提供这个选项。
- `anyOf`/`oneOf` 分支单独编译时只携带根上的 `$schema`/`$defs`/`definitions`；分支里指向根其它位置的引用（如 `#/properties/x` 或 `#`）无法解析，该分支会被跳过。
- 说明文字里有多段 JSON 时默认只取第一段。显式启用 `Fixer::with_unique_object()` 或 `--unique-object` 后，若开头的示例对象或选项数组是完整 JSON，且常规纠正后仍不合规，可从后面另起行的严格 JSON 对象中取唯一原样通过校验的一段。后续对象可带独占一行的 `Final answer:` 和三反引号围栏（无标签或 `json`）。遇到重复键、多解、额外说明或不完整的后续对象时保留原结果。
- 真实 OpenAI / Anthropic tool calling 坏输出的修复通过率：**尚无真实样本数据，未测**。

## 对比与基准

- 功能对比：[docs/comparison.md](docs/comparison.md)
- 效果与性能基准（合成语料，一条命令复现：`bench/run.sh <label> [reps]`）：[docs/benchmark.md](docs/benchmark.md)

## 开发

```bash
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
```
