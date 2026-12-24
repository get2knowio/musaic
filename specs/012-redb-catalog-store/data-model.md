# Data model: the evaluation's own artifacts

No table of the app changes in part 1.

## Workload

| Field | Meaning |
|---|---|
| `id` | `open`, `snapshot_save`, `review_read`, `findings_list`, `work_change`, `events_read`, `events_trim`, `startup_copy` |
| `calls` | the `musaic-db` functions it drives |
| `fixture` | the generated catalog and what is added to it |
| `equality` | how the two stores' results are compared before timing |

## Sample (one line of `samples.jsonl`)

`workload`, `store` (`sqlite` \| `redb`), `run`, `cache` (`cold` \| `warm`), `cache_setting`,
`connection` (`per_op` \| `open`), `millis`, `rss_peak_kib` (`null` off Linux), `file_bytes`, `commit`, `machine`.

## Summary row

`workload`, `store`, `commit`, `runs`, `median_ms`, `p10_ms`, `p90_ms`, `file_bytes`,
`file_bytes_compacted`, `rss_peak_kib`.

## Build row

`target` (`app` \| `app-estimated` \| `store-crate` \| `minimal-binary`), `store`, `commit`, `clean_build_s`, `incremental_build_s`,
`binary_bytes`, `dependency_count`.

## Inventory row

`file`, `line`, `module`, `statement kind`, `tables`, `class` (`point` \| `range` \|
`index` \| `join` \| `aggregate` \| `json` \| `hard`), `transactional` (which guarantee, if
any), `sketch` (for `index`, `join`, `aggregate`, `json`, `hard`).

## Decision

Rules (from the spec's clarification), the tables above, losses, gains, costs (research
D7), the recommendation the rules give, and what was not verified.

## Rules

- A timing counts only if the two stores returned equal results for that workload.
- A rule is evaluated on medians; a difference inside the measured spread is "no
  difference".
- The inventory's row count equals the script's statement count.
