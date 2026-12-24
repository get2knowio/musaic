# Store measurement

## Workloads

| workload | store | cache | setting | connection | runs | median ms | p10 ms | p90 ms | peak RSS KiB | file bytes |
|---|---|---|---|---|---|---|---|---|---|---|
| events_read | sqlite | cold | default | open | 15 | 397.78 | 381.78 | 426.61 | 67276 | 548970496 |
| events_read | sqlite | cold | default | per_op | 15 | 428.93 | 391.99 | 462.53 | 67276 | 548970496 |
| events_read | sqlite | warm | default | open | 15 | 348.48 | 296.92 | 389.72 | 67276 | 548970496 |
| events_read | sqlite | warm | default | per_op | 15 | 321.80 | 277.46 | 347.38 | 67276 | 548970496 |
| events_trim | sqlite | cold | default | open | 15 | 63.08 | 55.34 | 70.93 | 8636 | 550911048 |
| events_trim | sqlite | warm | default | open | 15 | 15.31 | 13.90 | 18.97 | 8636 | 550911048 |
| findings_list | sqlite | cold | default | open | 15 | 31.66 | 30.66 | 33.28 | 16768 | 548970496 |
| findings_list | sqlite | cold | default | per_op | 15 | 35.93 | 32.88 | 38.72 | 16768 | 548970496 |
| findings_list | sqlite | warm | default | open | 15 | 23.14 | 20.42 | 23.34 | 16768 | 548970496 |
| findings_list | sqlite | warm | default | per_op | 15 | 24.20 | 23.86 | 24.92 | 16768 | 548970496 |
| open | sqlite | cold | default | per_op | 15 | 2.45 | 2.15 | 3.06 | 6660 | 548970496 |
| open | sqlite | warm | default | per_op | 15 | 0.82 | 0.77 | 0.86 | 6660 | 548970496 |
| review_read | sqlite | cold | default | open | 15 | 125.22 | 117.76 | 135.61 | 22580 | 548970496 |
| review_read | sqlite | cold | default | per_op | 15 | 124.87 | 114.60 | 151.38 | 22580 | 548970496 |
| review_read | sqlite | warm | default | open | 15 | 34.56 | 33.65 | 39.35 | 22580 | 548970496 |
| review_read | sqlite | warm | default | per_op | 15 | 40.02 | 39.19 | 41.17 | 22580 | 548970496 |
| snapshot_save | sqlite | cold | default | open | 15 | 494.92 | 487.01 | 526.70 | 79552 | 550853368 |
| snapshot_save | sqlite | warm | default | open | 15 | 490.80 | 423.14 | 517.01 | 79552 | 550853368 |
| startup_copy | sqlite | cold | default | per_op | 15 | 3506.05 | 3362.06 | 3663.61 | 13140 | 548970496 |
| startup_copy | sqlite | warm | default | per_op | 15 | 3264.74 | 3122.29 | 3495.78 | 13140 | 548970496 |
| work_change | sqlite | cold | default | open | 15 | 34.97 | 29.34 | 43.83 | 9016 | 549048784 |
| work_change | sqlite | cold | default | per_op | 15 | 34.12 | 28.36 | 38.74 | 9016 | 548974592 |
| work_change | sqlite | warm | default | open | 15 | 1.20 | 1.05 | 1.46 | 9016 | 549703888 |
| work_change | sqlite | warm | default | per_op | 15 | 3.78 | 3.21 | 4.47 | 9016 | 548974592 |

## File size of the catalog

| store | as built | compacted |
|---|---|---|
| sqlite | 548970496 | 544473088 |
