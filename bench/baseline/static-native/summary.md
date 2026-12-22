# HTML to PDF Benchmark

Throughput, latency, CPU and cost below are medians across repetitions.
PSS is the largest sampled peak across repetitions.
Failed batch repetitions count as 0.0 PDF/s in throughput medians.

| Document | Engine | Workers | Repetitions | PDF/s | Valid PDF/s | Render Failures | Audit Failures | Batch Errors | p95 ms | CPU ms/PDF | Peak PSS MiB | Valid USD/1,000 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| columns | candidate | 1 | 2 | 9.15 | 9.15 | 0 | 0 | 0 | 108.8 | 110.0 | 28.9 | 0.010768 |
| columns | chromium | 1 | 2 | 3.00 | 3.00 | 0 | 0 | 0 | 355.3 | 887.5 | 437.2 | 0.032820 |
| columns | weasyprint | 1 | 2 | 2.88 | 2.88 | 0 | 0 | 0 | 349.6 | 335.0 | 50.2 | 0.034252 |
| contract | candidate | 1 | 2 | 7.75 | 7.75 | 0 | 0 | 0 | 130.5 | 132.5 | 31.0 | 0.012713 |
| contract | chromium | 1 | 2 | 2.77 | 2.77 | 0 | 0 | 0 | 363.7 | 970.0 | 452.3 | 0.035592 |
| contract | weasyprint | 1 | 2 | 2.91 | 2.91 | 0 | 0 | 0 | 345.0 | 340.0 | 53.1 | 0.033894 |
| images | candidate | 1 | 2 | 8.04 | 8.04 | 0 | 0 | 0 | 122.3 | 117.5 | 33.6 | 0.012245 |
| images | chromium | 1 | 2 | 2.40 | 2.40 | 0 | 0 | 0 | 429.7 | 1000.0 | 488.9 | 0.041062 |
| images | weasyprint | 1 | 2 | 7.22 | 7.22 | 0 | 0 | 0 | 137.7 | 140.0 | 57.9 | 0.013648 |
| invoice | candidate | 1 | 2 | 9.53 | 9.53 | 0 | 0 | 0 | 104.9 | 107.5 | 28.5 | 0.010339 |
| invoice | chromium | 1 | 2 | 3.11 | 3.11 | 0 | 0 | 0 | 349.4 | 870.0 | 437.5 | 0.031690 |
| invoice | weasyprint | 1 | 2 | 9.13 | 9.13 | 0 | 0 | 0 | 110.8 | 110.0 | 51.3 | 0.010784 |
| labels | candidate | 1 | 2 | 8.78 | 8.78 | 0 | 0 | 0 | 112.8 | 115.0 | 30.5 | 0.011216 |
| labels | chromium | 1 | 2 | 2.99 | 2.99 | 0 | 0 | 0 | 359.5 | 902.5 | 441.0 | 0.032994 |
| labels | weasyprint | 1 | 2 | 1.25 | 1.25 | 0 | 0 | 0 | 806.9 | 777.5 | 61.7 | 0.078868 |
| page-breaks | candidate | 1 | 2 | 8.98 | 8.98 | 0 | 0 | 0 | 110.5 | 112.5 | 29.2 | 0.010972 |
| page-breaks | chromium | 1 | 2 | 3.01 | 3.01 | 0 | 0 | 0 | 354.6 | 900.0 | 444.0 | 0.032673 |
| page-breaks | weasyprint | 1 | 2 | 5.63 | 5.63 | 0 | 0 | 0 | 179.8 | 177.5 | 51.8 | 0.017514 |
| real-business-letter | candidate | 1 | 2 | 9.19 | 9.19 | 0 | 0 | 0 | 109.1 | 107.5 | 28.7 | 0.010720 |
| real-business-letter | chromium | 1 | 2 | 2.80 | 2.80 | 0 | 0 | 0 | 374.2 | 925.0 | 451.1 | 0.035183 |
| real-business-letter | weasyprint | 1 | 2 | 8.54 | 8.54 | 0 | 0 | 0 | 118.2 | 117.5 | 53.2 | 0.011544 |
| real-enterprise-statement | candidate | 1 | 2 | 8.13 | 8.13 | 0 | 0 | 0 | 122.3 | 125.0 | 30.9 | 0.012125 |
| real-enterprise-statement | chromium | 1 | 2 | 2.56 | 2.56 | 0 | 0 | 0 | 405.7 | 1007.5 | 452.3 | 0.038603 |
| real-enterprise-statement | weasyprint | 1 | 2 | 1.70 | 1.70 | 0 | 0 | 0 | 624.9 | 577.5 | 64.1 | 0.058044 |
| real-inventory-labels | candidate | 1 | 2 | 8.92 | 8.92 | 0 | 0 | 0 | 112.0 | 115.0 | 29.8 | 0.011038 |
| real-inventory-labels | chromium | 1 | 2 | 2.80 | 2.80 | 0 | 0 | 0 | 367.8 | 920.0 | 443.7 | 0.035219 |
| real-inventory-labels | weasyprint | 1 | 2 | 2.42 | 2.42 | 0 | 0 | 0 | 430.4 | 405.0 | 55.7 | 0.040780 |
| real-multipage-invoice | candidate | 1 | 2 | 7.85 | 7.85 | 0 | 0 | 0 | 130.4 | 132.5 | 30.5 | 0.012559 |
| real-multipage-invoice | chromium | 1 | 2 | 2.59 | 2.59 | 0 | 0 | 0 | 392.8 | 980.0 | 461.2 | 0.037996 |
| real-multipage-invoice | weasyprint | 1 | 2 | 1.81 | 1.81 | 0 | 0 | 0 | 568.8 | 547.5 | 63.8 | 0.054537 |
| real-product-brochure | candidate | 1 | 2 | 9.39 | 9.39 | 0 | 0 | 0 | 105.8 | 107.5 | 28.9 | 0.010485 |
| real-product-brochure | chromium | 1 | 2 | 2.71 | 2.71 | 0 | 0 | 0 | 386.8 | 950.0 | 451.0 | 0.036322 |
| real-product-brochure | weasyprint | 1 | 2 | 1.19 | 1.19 | 0 | 0 | 0 | 842.3 | 805.0 | 54.5 | 0.082607 |
| real-technical-report | candidate | 1 | 2 | 8.36 | 8.36 | 0 | 0 | 0 | 121.7 | 120.0 | 29.6 | 0.011792 |
| real-technical-report | chromium | 1 | 2 | 2.69 | 2.69 | 0 | 0 | 0 | 392.9 | 957.5 | 448.5 | 0.036691 |
| real-technical-report | weasyprint | 1 | 2 | 3.62 | 3.62 | 0 | 0 | 0 | 277.4 | 275.0 | 61.9 | 0.027282 |
| svg | candidate | 1 | 2 | 9.56 | 9.56 | 0 | 0 | 0 | 106.6 | 105.0 | 28.5 | 0.010303 |
| svg | chromium | 1 | 2 | 3.12 | 3.12 | 0 | 0 | 0 | 349.2 | 850.0 | 442.1 | 0.031614 |
| svg | weasyprint | 1 | 2 | 7.91 | 7.91 | 0 | 0 | 0 | 129.1 | 127.5 | 54.4 | 0.012456 |
| table-1200 | candidate | 1 | 2 | 2.75 | 2.75 | 0 | 0 | 0 | 363.0 | 355.0 | 59.3 | 0.035813 |
| table-1200 | chromium | 1 | 2 | 1.19 | 1.19 | 0 | 0 | 0 | 875.2 | 1535.0 | 559.7 | 0.083008 |
| table-1200 | weasyprint | 1 | 2 | 0.12 | 0.12 | 0 | 0 | 0 | 9638.2 | 8272.5 | 132.4 | 0.855474 |
| table-240 | candidate | 1 | 2 | 7.16 | 7.16 | 0 | 0 | 0 | 140.1 | 142.5 | 33.7 | 0.013762 |
| table-240 | chromium | 1 | 2 | 2.47 | 2.47 | 0 | 0 | 0 | 413.4 | 1000.0 | 463.9 | 0.039819 |
| table-240 | weasyprint | 1 | 2 | 0.92 | 0.92 | 0 | 0 | 0 | 1091.1 | 1065.0 | 67.9 | 0.107205 |
| table-spans | candidate | 1 | 2 | 9.16 | 9.16 | 0 | 0 | 0 | 111.0 | 107.5 | 28.8 | 0.010777 |
| table-spans | chromium | 1 | 2 | 2.98 | 2.98 | 0 | 0 | 0 | 349.9 | 900.0 | 440.6 | 0.033061 |
| table-spans | weasyprint | 1 | 2 | 5.44 | 5.44 | 0 | 0 | 0 | 184.5 | 185.0 | 54.4 | 0.018113 |
| typography | candidate | 1 | 2 | 6.68 | 6.68 | 0 | 0 | 0 | 159.1 | 157.5 | 30.3 | 0.015211 |
| typography | chromium | 1 | 2 | 2.94 | 2.94 | 0 | 0 | 0 | 349.2 | 880.0 | 435.4 | 0.033550 |
| typography | weasyprint | 1 | 2 | 12.77 | 12.77 | 0 | 0 | 0 | 78.2 | 77.5 | 52.5 | 0.007730 |
