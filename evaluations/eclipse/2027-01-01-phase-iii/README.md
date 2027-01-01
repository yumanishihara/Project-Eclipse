# Qwen3.5-4B in Eclipse after Phase III

Measured on 2027-01-01 with the branch `phase-iii` (`86dd308`), with the same model file, runtime, settings, datasets and kind of computer as the [measurement before](../2027-01-01/README.md): Q4_K_M, llama.cpp b13735, prompt `prompt-3`, context 2048, CPU only, 4 cores, one run. Other tests ran during a part of the 85 applications, so the times of that file say little.

| | Before | After Phase III |
| --- | ---: | ---: |
| **Websites**, 166 cases: right decisions | 164 | 164 |
| Wrongly blocked / wrongly allowed | 1 / 1 | 1 / 1 |
| Exact label | 159 | 159 |
| **Tasks, applications, pages with text**, 46 cases: right decisions | 46 | 46 |
| **Applications**, 99 scored cases: right decisions | 98 | 98 |
| Wrongly blocked / wrongly allowed | 0 / 1 | 0 / 1 |
| Invalid answers or errors | 0 | 0 |

Every single answer is the same as before. The median time for a website was 4.7 s, and the runtime used 3.7 GB of RAM.

With a context of 1024, the smallest that Eclipse allows, the 46 cases were all right too, in a median time of 3.3 s.
