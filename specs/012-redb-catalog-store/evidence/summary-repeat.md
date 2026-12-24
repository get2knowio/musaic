# Store measurement

## Workloads

| workload | store | cache | setting | connection | runs | median ms | p10 ms | p90 ms | peak RSS KiB | file bytes |
|---|---|---|---|---|---|---|---|---|---|---|
| events_read | redb | cold | 64MiB | open | 15 | 41.44 | 40.15 | 42.21 | 54016 | 570429440 |
| events_read | redb | cold | default | open | 15 | 41.92 | 34.98 | 43.80 | 54136 | 570429440 |
| events_read | redb | warm | 64MiB | open | 15 | 22.36 | 22.18 | 22.57 | 54016 | 570429440 |
| events_read | redb | warm | default | open | 15 | 22.46 | 21.22 | 22.78 | 54136 | 570429440 |
| events_read | sqlite | cold | default | open | 15 | 372.12 | 365.57 | 376.25 | 67352 | 548970496 |
| events_read | sqlite | cold | default | per_op | 15 | 388.39 | 348.42 | 398.68 | 67352 | 548970496 |
| events_read | sqlite | warm | default | open | 15 | 334.75 | 266.49 | 337.83 | 67352 | 548970496 |
| events_read | sqlite | warm | default | per_op | 15 | 339.78 | 327.17 | 347.31 | 67352 | 548970496 |
| events_trim | redb | cold | 64MiB | open | 15 | 70.06 | 66.40 | 74.91 | 9700 | 570429440 |
| events_trim | redb | cold | default | open | 15 | 69.47 | 64.76 | 70.70 | 9612 | 570429440 |
| events_trim | redb | warm | 64MiB | open | 15 | 60.42 | 47.64 | 63.17 | 9700 | 570429440 |
| events_trim | redb | warm | default | open | 15 | 60.31 | 53.13 | 61.12 | 9612 | 570429440 |
| events_trim | sqlite | cold | default | open | 15 | 54.67 | 50.56 | 56.38 | 8648 | 550911048 |
| events_trim | sqlite | warm | default | open | 15 | 14.30 | 13.48 | 19.49 | 8648 | 550911048 |
| findings_list | redb | cold | 64MiB | open | 15 | 55.53 | 43.55 | 61.19 | 15224 | 570429440 |
| findings_list | redb | cold | default | open | 15 | 49.35 | 46.44 | 50.98 | 15272 | 570429440 |
| findings_list | redb | warm | 64MiB | open | 15 | 7.60 | 7.48 | 7.98 | 15224 | 570429440 |
| findings_list | redb | warm | default | open | 15 | 7.89 | 7.82 | 8.01 | 15272 | 570429440 |
| findings_list | sqlite | cold | default | open | 15 | 32.21 | 27.73 | 34.99 | 17152 | 548970496 |
| findings_list | sqlite | cold | default | per_op | 15 | 32.40 | 30.46 | 36.32 | 17152 | 548970496 |
| findings_list | sqlite | warm | default | open | 15 | 22.72 | 21.69 | 23.61 | 17152 | 548970496 |
| findings_list | sqlite | warm | default | per_op | 15 | 19.96 | 19.47 | 20.16 | 17152 | 548970496 |
| open | redb | cold | 64MiB | per_op | 15 | 0.77 | 0.63 | 1.07 | 6548 | 570429440 |
| open | redb | cold | default | per_op | 15 | 0.81 | 0.57 | 0.99 | 6480 | 570429440 |
| open | redb | warm | 64MiB | per_op | 15 | 0.24 | 0.16 | 0.34 | 6548 | 570429440 |
| open | redb | warm | default | per_op | 15 | 0.15 | 0.12 | 0.22 | 6480 | 570429440 |
| open | sqlite | cold | default | per_op | 15 | 2.36 | 1.89 | 2.63 | 6876 | 548970496 |
| open | sqlite | warm | default | per_op | 15 | 0.65 | 0.62 | 0.78 | 6876 | 548970496 |
| review_read | redb | cold | 64MiB | open | 15 | 203.46 | 199.05 | 223.18 | 51292 | 570429440 |
| review_read | redb | cold | default | open | 15 | 191.81 | 157.59 | 205.28 | 51168 | 570429440 |
| review_read | redb | warm | 64MiB | open | 15 | 25.70 | 25.15 | 28.76 | 51292 | 570429440 |
| review_read | redb | warm | default | open | 15 | 29.08 | 28.87 | 30.65 | 51168 | 570429440 |
| review_read | sqlite | cold | default | open | 15 | 84.91 | 81.67 | 88.83 | 22976 | 548970496 |
| review_read | sqlite | cold | default | per_op | 15 | 88.64 | 83.93 | 103.57 | 22976 | 548970496 |
| review_read | sqlite | warm | default | open | 15 | 37.89 | 37.04 | 39.42 | 22976 | 548970496 |
| review_read | sqlite | warm | default | per_op | 15 | 37.25 | 32.01 | 39.25 | 22976 | 548970496 |
| snapshot_save | redb | cold | 64MiB | open | 15 | 306.37 | 290.81 | 318.02 | 79456 | 570429440 |
| snapshot_save | redb | cold | default | open | 15 | 301.72 | 279.50 | 310.51 | 79620 | 570429440 |
| snapshot_save | redb | warm | 64MiB | open | 15 | 169.21 | 150.64 | 173.83 | 79456 | 570429440 |
| snapshot_save | redb | warm | default | open | 15 | 168.69 | 159.09 | 173.63 | 79620 | 570429440 |
| snapshot_save | sqlite | cold | default | open | 15 | 485.43 | 466.55 | 492.34 | 79788 | 550853368 |
| snapshot_save | sqlite | warm | default | open | 15 | 467.97 | 445.50 | 477.46 | 79788 | 550853368 |
| startup_copy | redb | cold | 64MiB | per_op | 15 | 4760.83 | 4661.27 | 4970.51 | 637172 | 570429440 |
| startup_copy | redb | cold | default | per_op | 15 | 4444.26 | 4282.84 | 4701.99 | 1116204 | 570429440 |
| startup_copy | redb | warm | 64MiB | per_op | 15 | 2371.87 | 2284.38 | 2423.47 | 637172 | 570429440 |
| startup_copy | redb | warm | default | per_op | 15 | 2419.40 | 2337.46 | 2453.68 | 1116204 | 570429440 |
| startup_copy | sqlite | cold | default | per_op | 15 | 3511.25 | 3380.32 | 3761.26 | 13248 | 548970496 |
| startup_copy | sqlite | warm | default | per_op | 15 | 3239.64 | 3089.52 | 3292.06 | 13248 | 548970496 |
| work_change | redb | cold | 64MiB | open | 15 | 3.16 | 2.61 | 3.42 | 7148 | 570429440 |
| work_change | redb | cold | default | open | 15 | 2.79 | 2.55 | 3.27 | 7132 | 570429440 |
| work_change | redb | cold | quick_repair | open | 15 | 3.44 | 2.96 | 3.91 | 7160 | 570429440 |
| work_change | redb | warm | 64MiB | open | 15 | 1.03 | 0.86 | 1.39 | 7148 | 570429440 |
| work_change | redb | warm | default | open | 15 | 1.07 | 0.88 | 1.22 | 7132 | 570429440 |
| work_change | redb | warm | quick_repair | open | 15 | 1.18 | 0.92 | 1.35 | 7160 | 570429440 |
| work_change | sqlite | cold | default | open | 15 | 24.57 | 22.46 | 26.57 | 9252 | 549048784 |
| work_change | sqlite | cold | default | per_op | 15 | 23.83 | 22.26 | 27.79 | 9252 | 548974592 |
| work_change | sqlite | warm | default | open | 15 | 1.05 | 0.92 | 1.65 | 9252 | 549703888 |
| work_change | sqlite | warm | default | per_op | 15 | 2.97 | 2.39 | 3.27 | 9252 | 548974592 |

## File size of the catalog

| store | as built | compacted |
|---|---|---|
| redb | 570429440 | 535564288 |
| sqlite | 548970496 | 544473088 |
