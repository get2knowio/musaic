# Store measurement

## Workloads

| workload | store | cache | setting | connection | runs | median ms | p10 ms | p90 ms | peak RSS KiB | file bytes |
|---|---|---|---|---|---|---|---|---|---|---|
| events_read | redb | cold | 64MiB | open | 15 | 42.94 | 42.09 | 44.92 | 54012 | 570429440 |
| events_read | redb | cold | default | open | 15 | 44.58 | 43.90 | 46.22 | 53904 | 570429440 |
| events_read | redb | warm | 64MiB | open | 15 | 22.35 | 22.07 | 22.77 | 54012 | 570429440 |
| events_read | redb | warm | default | open | 15 | 22.49 | 22.38 | 24.57 | 53904 | 570429440 |
| events_read | sqlite | cold | default | open | 15 | 406.08 | 360.62 | 424.17 | 67356 | 548970496 |
| events_read | sqlite | cold | default | per_op | 15 | 395.93 | 378.25 | 403.32 | 67356 | 548970496 |
| events_read | sqlite | warm | default | open | 15 | 341.60 | 335.20 | 374.46 | 67356 | 548970496 |
| events_read | sqlite | warm | default | per_op | 15 | 345.65 | 270.49 | 354.14 | 67356 | 548970496 |
| events_trim | redb | cold | 64MiB | open | 15 | 70.49 | 67.47 | 79.68 | 9464 | 570429440 |
| events_trim | redb | cold | default | open | 15 | 70.48 | 67.85 | 71.98 | 9436 | 570429440 |
| events_trim | redb | warm | 64MiB | open | 15 | 60.62 | 59.43 | 63.04 | 9464 | 570429440 |
| events_trim | redb | warm | default | open | 15 | 60.32 | 58.37 | 61.61 | 9436 | 570429440 |
| events_trim | sqlite | cold | default | open | 15 | 54.08 | 46.28 | 57.02 | 8804 | 550911048 |
| events_trim | sqlite | warm | default | open | 15 | 13.87 | 13.50 | 15.08 | 8804 | 550911048 |
| findings_list | redb | cold | 64MiB | open | 15 | 59.81 | 52.17 | 75.82 | 15196 | 570429440 |
| findings_list | redb | cold | default | open | 15 | 67.52 | 63.24 | 77.86 | 15124 | 570429440 |
| findings_list | redb | warm | 64MiB | open | 15 | 8.36 | 8.19 | 8.52 | 15196 | 570429440 |
| findings_list | redb | warm | default | open | 15 | 9.59 | 8.53 | 13.65 | 15124 | 570429440 |
| findings_list | sqlite | cold | default | open | 15 | 33.75 | 31.44 | 45.23 | 17216 | 548970496 |
| findings_list | sqlite | cold | default | per_op | 15 | 38.90 | 35.32 | 40.82 | 17216 | 548970496 |
| findings_list | sqlite | warm | default | open | 15 | 22.85 | 22.63 | 23.71 | 17216 | 548970496 |
| findings_list | sqlite | warm | default | per_op | 15 | 26.60 | 25.30 | 27.69 | 17216 | 548970496 |
| open | redb | cold | 64MiB | per_op | 15 | 0.85 | 0.76 | 1.34 | 6500 | 570429440 |
| open | redb | cold | default | per_op | 15 | 1.32 | 0.98 | 2.50 | 6496 | 570429440 |
| open | redb | warm | 64MiB | per_op | 15 | 0.32 | 0.22 | 0.70 | 6500 | 570429440 |
| open | redb | warm | default | per_op | 15 | 0.17 | 0.12 | 0.28 | 6496 | 570429440 |
| open | sqlite | cold | default | per_op | 15 | 2.28 | 1.82 | 2.67 | 6836 | 548970496 |
| open | sqlite | warm | default | per_op | 15 | 0.87 | 0.81 | 1.01 | 6836 | 548970496 |
| recovery_open | redb | cold | default | per_op | 15 | 2031.25 | 1800.08 | 2172.85 | - | 570429440 |
| recovery_open | redb | cold | quick_repair | per_op | 15 | 1.58 | 1.15 | 2.17 | - | 570429440 |
| recovery_open | redb | warm | default | per_op | 15 | 372.81 | 354.93 | 435.22 | - | 570429440 |
| recovery_open | redb | warm | quick_repair | per_op | 15 | 0.78 | 0.59 | 1.59 | - | 570429440 |
| recovery_open | sqlite | cold | default | per_op | 15 | 3.14 | 2.60 | 3.44 | - | 548970496 |
| recovery_open | sqlite | warm | default | per_op | 15 | 1.31 | 1.18 | 1.50 | - | 548970496 |
| review_read | redb | cold | 64MiB | open | 15 | 229.91 | 200.76 | 269.42 | 51144 | 570429440 |
| review_read | redb | cold | default | open | 15 | 212.94 | 189.03 | 265.48 | 51156 | 570429440 |
| review_read | redb | warm | 64MiB | open | 15 | 31.69 | 30.63 | 33.36 | 51144 | 570429440 |
| review_read | redb | warm | default | open | 15 | 35.39 | 32.03 | 39.61 | 51156 | 570429440 |
| review_read | sqlite | cold | default | open | 15 | 124.11 | 97.74 | 148.29 | 23048 | 548970496 |
| review_read | sqlite | cold | default | per_op | 15 | 127.56 | 106.23 | 155.90 | 23048 | 548970496 |
| review_read | sqlite | warm | default | open | 15 | 32.90 | 32.39 | 35.49 | 23048 | 548970496 |
| review_read | sqlite | warm | default | per_op | 15 | 40.06 | 38.69 | 45.43 | 23048 | 548970496 |
| snapshot_save | redb | cold | 64MiB | open | 15 | 328.64 | 312.26 | 346.38 | 79420 | 570429440 |
| snapshot_save | redb | cold | default | open | 15 | 315.09 | 301.10 | 333.83 | 79460 | 570429440 |
| snapshot_save | redb | warm | 64MiB | open | 15 | 172.32 | 167.50 | 183.26 | 79420 | 570429440 |
| snapshot_save | redb | warm | default | open | 15 | 171.97 | 155.08 | 191.22 | 79460 | 570429440 |
| snapshot_save | sqlite | cold | default | open | 15 | 493.04 | 423.55 | 512.51 | 79844 | 550853368 |
| snapshot_save | sqlite | warm | default | open | 15 | 480.12 | 463.49 | 501.83 | 79844 | 550853368 |
| startup_copy | redb | cold | 64MiB | per_op | 15 | 4310.51 | 4148.37 | 4485.03 | 637180 | 570429440 |
| startup_copy | redb | cold | default | per_op | 15 | 4294.99 | 4136.07 | 4438.11 | 1116192 | 570429440 |
| startup_copy | redb | warm | 64MiB | per_op | 15 | 2370.42 | 2304.84 | 2435.25 | 637180 | 570429440 |
| startup_copy | redb | warm | default | per_op | 15 | 2346.17 | 2271.93 | 2419.77 | 1116192 | 570429440 |
| startup_copy | sqlite | cold | default | per_op | 15 | 3659.80 | 3553.83 | 3840.52 | 13316 | 548970496 |
| startup_copy | sqlite | warm | default | per_op | 15 | 3370.00 | 3251.25 | 3412.92 | 13316 | 548970496 |
| work_change | redb | cold | 64MiB | open | 15 | 3.13 | 2.82 | 3.55 | 7032 | 570429440 |
| work_change | redb | cold | default | open | 15 | 3.33 | 2.93 | 4.38 | 7092 | 570429440 |
| work_change | redb | cold | quick_repair | open | 15 | 2.81 | 2.32 | 3.60 | 7224 | 570429440 |
| work_change | redb | warm | 64MiB | open | 15 | 1.32 | 1.00 | 2.17 | 7032 | 570429440 |
| work_change | redb | warm | default | open | 15 | 1.05 | 0.82 | 1.27 | 7092 | 570429440 |
| work_change | redb | warm | quick_repair | open | 15 | 1.57 | 1.17 | 1.90 | 7224 | 570429440 |
| work_change | sqlite | cold | default | open | 15 | 20.05 | 17.76 | 24.64 | 9164 | 549048784 |
| work_change | sqlite | cold | default | per_op | 15 | 28.99 | 24.08 | 33.19 | 9164 | 548974592 |
| work_change | sqlite | warm | default | open | 15 | 1.02 | 0.83 | 1.18 | 9164 | 549703888 |
| work_change | sqlite | warm | default | per_op | 15 | 3.32 | 3.00 | 3.47 | 9164 | 548974592 |

## File size of the catalog

| store | as built | compacted |
|---|---|---|
| redb | 570429440 | 535564288 |
| sqlite | 548970496 | 544473088 |

## Builds (release)

| target | store | runs | clean s | incremental s | stripped binary bytes | dependencies |
|---|---|---|---|---|---|---|
| app | sqlite | 3 | 271.0 | 71.5 | 32835240 | 406 |
| minimal-binary | redb | 3 | 16.3 | 4.9 | 1428368 | 26 |
| minimal-binary | sqlite | 3 | 53.7 | 5.8 | 2598824 | 42 |
| store-crate | redb | 3 | 15.7 | 4.8 | - | 26 |
| store-crate | sqlite | 3 | 54.7 | 5.5 | - | 41 |
| app-estimated | redb | - | 233.6 | 70.6 | 31664784 | - |

`app-estimated` is not a build: it is the app with SQLite, less the minimal SQLite program's figure, plus the minimal redb program's.
