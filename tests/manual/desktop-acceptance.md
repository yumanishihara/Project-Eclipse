# Desktop Acceptance

Checks that need a real computer. **The complete checklist has not been recorded as an accepted native run.** The [validation record](phase-ii-validation.md) includes historical owner observations as well as automated coverage. The owner additionally confirms reliable restriction of unrelated desktop applications during focus sessions, with lower classification accuracy than websites; see [current evidence](../../docs/requirements.md#post-stabilization-baseline). These scoped observations do not retrospectively mark the individual checks below as passed. This checklist is for the branch `phase-iii`.

Unless something else is said, "browser" means Chrome; [the other browsers](#9-other-browsers) have a section of their own. Use a separate browser profile and invented tasks, pages and explanations only. For each check, note the date, commit, Windows and Chrome version, settings, what you expected, what happened, and pass, fail, blocked or not run. Requirement and defect IDs refer to the [register](../../docs/requirements.md). A corrected defect that appears again is a failure.

To record memory, use Task Manager → Details with the columns **Peak working set**, **Working set** and **Dedicated GPU memory** for `llama-server.exe`, `eclipse-desktop.exe` and `msedgewebview2.exe`. Eclipse shows its own values under **Settings → Local AI**, and `ai.log` in the data folder records them. Write down which value comes from where. Estimates are not measurements.

## Windows 11

### 1. Installation

- [ ] The installer runs without administrator rights. The SmartScreen warning is as described in the [guide](../../docs/desktop-guide.md).
- [ ] The first start explains what Eclipse observes and blocks. **Quit Eclipse** there ends it, and nothing was observed. **Agree and continue** leads to the next step.
- [ ] The setup: each step looks right in light and dark mode, at 100% and 200% scaling, and with animations turned off in the system. Follow its instructions for a browser without other help; the step is marked as done by itself. The browser stays usable for 10 minutes after **Begin**.
- [ ] The proposed model fits this computer. After the download it is tested by itself, and `llama-server.exe` ends within a minute. Close Eclipse during the download: it continues at the same step.
- [ ] The tutorial can be finished without a real session, task or schedule. After that, **Settings → Focus Sessions** is unchanged.
- [ ] The summary names what is missing. **Delete this file** names the file that you downloaded and deletes only that. Move the file first: then nothing is offered. **Begin using Eclipse** opens the chatbar, and the setup does not open at the next start.
- [ ] After installing over an older version that was already in use, the setup does not open. **Settings → General → Setup and tutorial** opens it, also without the internet.
- [ ] Over an installation of "Project Eclipse" 0.4.1: only "Eclipse" is left under the installed apps, in the start menu and at sign-in, and tasks, settings and the model are still there.
- [ ] After loading the extension folder, Eclipse shows **Chrome connected** within 30 seconds.
- [ ] Installing again over a running Eclipse with Chrome open reports no locked file, keeps the settings and reconnects within a minute.
- [ ] **Repair connections** works after `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.project_eclipse.host` was deleted.

### 2. Window, Tray and Background

- [ ] Compare the chatbar, the answers, the session indicator and the settings with the sketches in `.CLAUDE/Phase III Resources/`, in light and dark mode.
- [ ] The chevron is above the middle of the taskbar, also with a taskbar that hides itself, at 200% scaling and after a change of the resolution. It opens the chatbar with the keyboard focus in the text field. It never covers a button of the taskbar.
- [ ] The windows of Eclipse do not take the focus from the program in use, except the chatbar and the settings when you open them.
- [ ] A program or video in full screen hides the chevron and the session indicator. Both come back afterwards.
- [ ] **Settings → General → While a page/app is checked**: with **Show nothing**, no "Evaluating …" appears for pages and programs. With **Show a small notice**, exactly one appears for each. With **Cover the page**, the page is covered and programs get the notice.
- [ ] With **Show a small notice**: the session indicator is at the bottom right. It moves up only while "Evaluating …" is shown there, and back afterwards. Both boxes have the same colors, in light and dark mode.
- [ ] Move the session indicator to another screen. It stays there, also with a long task name opened.
- [ ] Closing the settings ends their web view. One of the chatbar stays. Note the memory with and without the settings.
- [ ] With no window open, a page is still checked, a schedule still starts, and a limit still counts.
- [ ] Clicking the tray icon opens the chatbar. Starting Eclipse a second time does too.
- [ ] **Quit Eclipse** ends `eclipse-desktop.exe` and `llama-server.exe` and releases rules and overlays. Popup blocking stays as it was.
- [ ] During a session started by hand, one of a schedule, and while a schedule waits for its task: **Quit Eclipse** in the menu of the tray icon and in the status panel is disabled and says why. It works again directly after the session ended, was skipped or ran out.
- [ ] During a session, closing the settings and Alt+F4 in the chatbar end neither Eclipse nor the blocking.
- [ ] Ending `eclipse-desktop.exe` in Task Manager works during a session, also ends `llama-server.exe` and every cover, and Eclipse does not start again by itself. In the browser, overlays disappear, and the blocklist ends with the session, at most 30 minutes later.
- [ ] Autostart starts Eclipse in the tray after signing in, without the settings.
- [ ] Shutting down, restarting and signing out are not delayed, also not during a session. After the next start, a session that has not ended continues.
- [ ] The chatbar and the settings are usable at 100% and 200% scaling, in light and dark mode, with the keyboard and with Narrator.

### 3. Browser

- [ ] A site on the blocklist is redirected during a session, and opens again after the session when the address is entered again.
- [ ] A page that does not fit is covered, one that fits is not. Switch tabs during a check: only the page in use is checked, and it is checked again on return.
- [ ] Switch to another program during a check and back.
- [ ] Open a search result that marks text on the page (its address contains `#:~:text=`). It is checked like any other.
- [ ] End `llama-server.exe` during a session: every page opened then says that it is not checked, the button of the extension shows "!", and the status light of the chatbar says why. Soon afterwards the open page is checked without a reload.
- [ ] On an invented page that changes its address, title or text without loading, the new content is checked.
- [ ] A page with a password field on an ordinary website is not read or checked. The popup says why.
- [ ] With a task that has nothing to do with money, open a known banking website such as `paypal.com`: it is covered, and **Dispute** in the chatbar shows only the name of the website. After an accepted explanation every page of it is open.
- [ ] With the task "Answer my emails", `mail.google.com` stays open. Sign-in websites such as `accounts.google.com` stay open with any task.
- [ ] Afterwards the name of these websites is in no file of `%LOCALAPPDATA%\ProjectEclipse`.
- [ ] In a private window the same websites are not checked. The popup says so.
- [ ] Without **Allow in Incognito**, Eclipse and the popup say that Incognito windows are not covered, and the browser is minimized after 20 seconds of use.
- [ ] Turn on **Allow in Incognito** for Eclipse at `chrome://extensions` and open a new Incognito window. The status in Eclipse changes within seconds.
- [ ] During a session, a suitable and an unsuitable page get the same decisions as in a regular window. The first check shows a note about it.
- [ ] Block an Incognito page, then use another window and return: the cover turns neutral, and the page is checked again.
- [ ] With the browser open and the extension loaded from the folder of Eclipse, install a newer version over the old one and start it. The browser is connected again by itself and a reloaded page is checked.
- [ ] A blocked Incognito page offers no explanation and does not mention the chatbar. It is not in the lists of Eclipse, and its address is in no file of `%LOCALAPPDATA%\ProjectEclipse`.
- [ ] A site on the blocklist shows Chrome's message `ERR_BLOCKED_BY_CLIENT`.
- [ ] Use up a daily limit partly in a regular and partly in an Incognito window. Both count together.
- [ ] Turn the permission off again while an Incognito page is blocked. The cover disappears and the browser counts as incomplete.
- [ ] Popup blocking and entries that are blocked always work independently of each other, and neither starts AI.
- [ ] End `eclipse-desktop.exe` during a session: AI overlays go away, blocklist rules stay and are released at the end of the session or after 30 minutes, plus about a minute for the alarm. Note the real time.
- [ ] The same with Chrome closed in between, and with the computer asleep.
- [ ] After an update from a version with the **Website blocking** switch turned on, the popup still shows it. **Move to Eclipse** adds the five websites to the blocklist, they stay blocked, and the switch disappears.

### 4. Sessions

- [ ] A productive task is accepted, the answer disappears after a second, and the session starts. A meaningless one and a recreational one are rejected with a reason, and **Use this task anyway** works. Canceling during the check leaves nothing behind.
- [ ] Without a model, the session starts and the task is shown as not checked.
- [ ] A schedule without a task covers every screen, blurred, except the taskbar and the chatbar. Ordinary pages and programs wait. Task Manager, settings, the start menu, sign-out, Narrator and Magnifier stay usable. **Skip this session** ends the wait.
- [ ] Create a schedule that begins in two minutes, with **Assign a specific task**. Without a description it is refused. Change the task with **Edit**. When it begins, nothing is covered, no question appears, and the chatbar and the session indicator show the task. A page that does not fit is covered, and one that fits stays open.
- [ ] In that session, the task cannot be edited, finished or deleted in the chatbar and the settings. **Dispute** works and leaves the task as it is. Restart Windows, and let the computer sleep for a minute: the task is the same and still fixed. **End this session** works, and the session does not begin again in the same window.
- [ ] A schedule from before the update works as before and asks for a task.
- [ ] A schedule ends at the right time. Test sleep across the start and the end, a restart of Windows during a session, and a changed clock and time zone.
- [ ] Write a part of an earlier task, with a small error: it is suggested. Its summary and the number of sessions are right under **Settings → Blocking → Saved tasks**.
- [ ] Keep an accepted page for a task. It opens in the next session with this task and not with another one.
- [ ] Finish a task during a schedule: after 30 seconds without typing, the screen is covered. Typing delays it.
- [ ] Locked settings are disabled during a focus session and work again afterwards.
- [ ] **Keep AI evaluation active outside focus sessions**: a recreational task is accepted, what does not belong to it is blocked, and the screen is never covered.
- [ ] After a session, open ten pages and programs: `llama-server.exe` does not start, and the number of saved decisions stays 0.

### 5. Applications

- [ ] Nothing is minimized before the agreement at the first start.
- [ ] With **Show a small notice**, open a new program during a session and stay in it. After about two seconds "Evaluating …" appears at the bottom right and ends with the decision. Type and click meanwhile, also where the label is: the program reacts as usual and keeps the focus.
- [ ] Task "Writing emails": Visual Studio Code with a project and GitHub Desktop are minimized a few seconds after they come to the front. The list of blocked entries in the chatbar names them "Visual Studio Code" and "GitHub Desktop". Outlook stays.
- [ ] Change the task to "Writing Python code" without ending the session: both stay open. Change it back: they are minimized again.
- [ ] A chat program such as Discord without a telling title stays open, and with **Strict block** it is minimized.
- [ ] Switch between checked programs: no label. Switch away during a check: the label ends at once, and nothing is minimized.
- [ ] End `llama-server.exe` during a check: the label says that the program was not checked.
- [ ] The label at 200% scaling, on a second screen, and over a program in full screen. Games in exclusive full screen may hide it.
- [ ] A program on the blocklist is minimized during a session. It is not closed, and unsaved text is still there.
- [ ] Restore the program ten times: there is no flicker, and Eclipse explains it at most once a minute.
- [ ] Test a Store application, a program in full screen, a program with administrator rights (it stays, without an error), two screens and virtual desktops.
- [ ] Password managers and mail programs are not judged.
- [ ] Test with the screen readers and other tools you rely on. Report programs that should be protected.
- [ ] An explanation allows a program until the time shown.

- [ ] During a session, turn the extension off at `chrome://extensions`. After 2 minutes of use, the browser is minimized and not closed, and Eclipse says why. **Open for 10 minutes** keeps it usable for that time, three times. The same without a session.
- [ ] Turn the extension on again: the restriction ends within seconds. Restart the browser during a session: it is not minimized.
- [ ] Another browser with the extension is never affected. Quitting Eclipse ends the restriction.

### 6. Limits

- [ ] Set 2 minutes for a website and for a program. Time counts only while they are in front, once, also with two browser windows.
- [ ] Afterwards the open page is covered, a new visit is redirected and the program is minimized, with and without a session. `llama-server.exe` does not run.
- [ ] More minutes, switching the limit off and removing it work at once.
- [ ] The count starts again after midnight. It continues after a restart on the same day.
- [ ] With Chrome closed, the limit says that it is not tracked.

### 7. Model and Memory

- [ ] Qwen3.5-4B `Q4_K_M` loads. Note the device shown, the loading time and the memory.
- [ ] Measure, separately for **CPU only** and **GPU only**: free RAM and GPU memory before; the peak while loading; during ten checks; one minute later; one minute after the session; without a window.
- [ ] **GPU only**: compare the device shown with Task Manager. RAM should stay far below the size of the model. With a model that is too large, it fails with an explanation and never runs on the CPU alone.
- [ ] With an integrated and a dedicated GPU, or two dedicated ones: the right one is used, and its free memory is shown.
- [ ] **Automatic** says why if it uses the CPU.
- [ ] End `llama-server.exe` in Task Manager: the page stays open and AI recovers.
- [ ] Start and stop five sessions quickly, also while the model loads: there is never more than one `llama-server.exe`, and none at the end.
- [ ] With a program that uses much memory, AI pauses, says so and resumes. Do not use up all memory.
- [ ] A text file renamed to `.gguf` is refused with a clear message.
- [ ] Ten pages that fit a task and ten that do not: note each label and the time.
- [ ] A sensible explanation is accepted and a meaningless one rejected.
- [ ] Keep your usual programs open, with Chrome and ten tabs. The model loads or Eclipse says how much memory is missing. Nothing has to be closed.
- [ ] Time the first check after the start of the model and nine more, on the CPU and on the GPU. `ai.log` has the loading time and the time of the first answer inside llama.cpp. Delete the **Saved decisions** in between, so that every visit is checked.
- [ ] Check a long page. After **Longest check in seconds** (20) the page stays open and a note says that it was not checked.
- [ ] Set the longest check to 10 seconds with **CPU only** and a large model: checks that take longer leave the page open. Each page says so. After several in a row the chatbar says that the model is too slow, and the model stays loaded. Set it back to 20.
- [ ] **Download a model**: note which models Eclipse says fit, and compare with the computer. Download Qwen3.5-4B, stop, quit Eclipse, start it and continue. The model is used afterwards, also without the internet.
- [ ] Turn off the network during a download: Eclipse waits, tries again and says so. **Delete** frees the space.

For a separately authorized accuracy run, use this in `apps/desktop`. It uses the prompt, options and decisions of the application with the cases in `evaluations/`. Use `--backend cpu` for a separate CPU run; `--limit 20` limits the number of cases, not the timeout. Choose a new output filename for every run, outside preserved historical results: the tool can overwrite the named file.

```powershell
cargo run --release --locked -p eclipse-core --example pipeline -- --runtime "<folder>\llama-server.exe" --model "<file>.gguf" --backend gpu --output "<new-output-file>.json" ../../evaluations/test_cases.json ../../evaluations/production_test_cases.json
```

#### Memory with a dedicated GPU

For Windows with a dedicated GPU that holds the whole model. It needs Python 3.9 or newer and, for this file, no other package. Record the model, quantization, backend, drivers, settings and open programs. The historical 250/850/350 MB observations below came from one owner laptop with Qwen3.5-4B Q4_K_M, not a universal memory budget for every model or driver. Keep observations distinct from runtime admission thresholds.

1. Restart the computer or note which programs are open, and use the same ones for every run.
2. Start Eclipse, choose **GPU only** and close its window. From the repository root, start `python evaluations/measure_app_memory.py --output "<new-memory-output>.json"` with a new output path outside historical results. Wait 30 seconds: state "before the model".
3. Open the window, start a session with a task, and wait until AI is ready. States "loading" and "loaded, no check yet". Wait another 30 seconds.
4. Open 20 different pages, one after another, for 5 seconds each. States "checking" and "between checks".
5. End the session and wait 30 seconds. State "after unloading". Press Ctrl+C and keep the output.

- [ ] Every state appears. In `ai.log`, the start is "whole model" with "about 600 MB of RAM", and a line after the start of Eclipse says how much RAM was free.
- [ ] Report the peak of all Eclipse processes, "before the model" and "checking". Compare with the historical observations (at most 850 MB, about 250 MB and about 350 MB respectively) only after identifying configuration differences; investigate divergence rather than asserting a universal pass threshold.
- [ ] The working set of llama.cpp does not grow from the fifth to the twentieth page.
- [ ] After unloading, all of Eclipse is back at the value before the model, plus or minus 30 MB.
- [ ] Little RAM: end the session, then start `python evaluations/measure_app_memory.py --leave-free 700` and a session. The allocator targets about 700 MB free, subject to its safety floor and available commit; it does not deliberately fill down to 600 MB. Record actual free RAM while loading and checking. With the whole model on a dedicated GPU, the configured RAM reserve must not trigger a pause; if free RAM later falls below 600 MB, record whether checks continue. The allocator releases its allocation at the end. The computer can become slow, so save your work first.
- [ ] Too little RAM: keep other programs open until Task Manager shows less than 600 MB available, then start a session. AI does not start, the message says "600 MB must be free" and how much is, and the blocklist still works. Close programs: AI starts within about two minutes. If you do not get below 600 MB, note "not run".
- [ ] Too little GPU memory: start a program that uses most of it, such as a game, then a session with **GPU only**. The model is shared with the CPU, or the message says how much GPU memory is missing.
- [ ] With an NVIDIA GPU and **CPU only**: `llama-server.exe` uses no dedicated GPU memory.
- [ ] Block a website and minimize a program during these steps. Both still work.

For the historical 166-case comparison, use the pipeline command above with `test_cases.json`, `supplemental_test_cases.json` and `political_test_cases.json` as its dataset arguments, and a new output path. The recorded CPU run gave 164 right decisions and 159 exact labels with `prompt-2`; the baseline now uses `prompt-3`, so report the actual prompt/runtime/model/backend rather than treating the old score as a current guarantee. See [production-pipeline evidence](phase-ii-validation.md#production-pipeline).

### 8. Removal

- [ ] A removed task, limit and list entry is no longer in any file of `%LOCALAPPDATA%\ProjectEclipse`.
- [ ] Uninstalling removes the program folder, the autostart entry and the registration of the messaging host. Data is deleted only if chosen.

### 9. Other Browsers

For Edge, Brave, Opera, Vivaldi and Firefox, as far as you use them. Note the version.

- [ ] Eclipse lists the browser if it is installed, and not if it is not.
- [ ] The steps under **Install extension** are right for this browser. It is shown as connected under its own name, also when two browsers are open.
- [ ] A site on the blocklist is redirected, a page that does not fit is covered, and an explanation opens it.
- [ ] The switch for private windows is where Eclipse says. With it, private windows follow the rules; without it, Eclipse says that they are not covered.
- [ ] One limit counts together in two browsers.
- [ ] Firefox: after a restart the extension is gone, Eclipse notices it during a session, and loading it again restores access.
- [ ] Safari on a Mac is listed as not supported.

### 10. Updates

Only with a build that has an address and a key.

- [ ] **Check for updates** finds a newer version, **Download update** shows the progress, and **Install and restart** keeps tasks, settings and the model.
- [ ] A changed file is refused. During a focus session nothing can be installed. Without the internet there is only a message.

## macOS

On a real computer, only one start is known, on a MacBook Air M1 with 8 GB, where the model was refused for lack of memory. **No compatibility is claimed**, neither for Apple Silicon in general nor for the MacBook Neo (A18 family, 8 GB of unified memory), the intended minimum. CI builds it, starts it and tests the core on a virtual Mac.

Build it as described in the [guide](../../docs/desktop-guide.md#build-it-yourself).

- [ ] Note model, chip, memory and macOS version.
- [ ] Moved to **Applications** and allowed in the system settings, it starts. The icon appears in the menu bar, with the remaining time during a session. Closing the settings keeps it running, and **Quit Eclipse** ends it and `llama-server`.
- [ ] The setup, as under [Installation](#1-installation). It asks for the Accessibility permission and notices when it was given. With the disk image still open, the last step offers to delete it, closes it and deletes only its file.
- [ ] Sections 3, 4, 6 and 9 above, with Chrome.
- [ ] Without the Accessibility permission, an application that does not fit is hidden, and comes back from the Dock with its content.
- [ ] With it, only the window is minimized, and titles are used. Taking the permission away again causes no error.
- [ ] Finder, Dock, System Settings, Activity Monitor, VoiceOver and the window to force applications to quit are never hidden.
- [ ] Autostart, sleep during a session, and signing out.
- [ ] The recommended model on the GPU (Metal). In Activity Monitor, note the memory, compressed memory, swap and memory pressure while loading, working and idle. Memory is shared, so there is one number, not two. Repeat with ten tabs open.
- [ ] End Eclipse in Activity Monitor and check that `llama-server` ends too.

### MacBook Air M1 with 8 GB

Do this once with Qwen3.5-2B, then with 4B and 0.8B if there is time. Keep **Activity Monitor → Memory** open and note, at each step marked **M**, the used memory, cached files, compressed memory, swap used, color of the memory pressure, and the memory of `llama-server`. The time limit stays at its default.

1. Restart the Mac. Open Chrome with ten ordinary tabs and one productivity application, such as Pages or Word. Wait two minutes. **M**
2. Start Eclipse. Under **Settings → Local AI**, download and choose the model. Eclipse must not call the 2B or 0.8B the best one for this computer.
3. Note the available system RAM and the memory pressure shown there. The available RAM should be close to 8 GB less the used memory, in the same moment.
4. Start a session with a task, for example "Write an essay about the French Revolution". **M** while the model loads, and again when the state is ready.
   - Refused: copy the message. It must name the needed and the available RAM and must not call the limit of Metal free memory. Close tabs until the needed amount is there. Eclipse must load the model by itself within a few minutes.
   - Loaded although the pressure turns red: stop, and report it.
5. Under **Settings → Local AI**, copy "Runs on" and, under **Advanced**, "llama.cpp reports". On an M1, nearly the whole model should be under `MTL0 model`. If "Runs on" says "GPU and CPU", the GPU does not calculate with everything.
6. Open five pages that fit the task and five that do not, one after the other. Note which were blocked and about how long each took. The 2B lets about half of the unrelated pages through, and the 0.8B nearly all. That is no error of the application. **M**
7. Bring an unrelated application to the front, and answer a block with a reason once. A bad reason must be refused.
8. Work for 20 minutes with the session running: type, scroll, and change tabs. Note pauses of the AI, stutter and heat. **M**
9. End the session. After the time set for unloading, `llama-server` must be gone and the used memory lower. **M**
10. Quit Eclipse. No `llama-server` may be left.

Passed for a model means: loaded without red pressure, swap grew by less than about 500 MB, no check without an answer, and the Mac stayed usable. A refusal with a correct message is safe, but means that the model does not fit this use.

#### With a heavy application

Use the model that worked best above. Have a stopwatch ready and note the time of each event.

1. Restart the Mac. Open Chrome with 10 ordinary tabs, start Eclipse and begin a session of 60 minutes. Wait until AI is ready. **M**
2. Open Autodesk Fusion with a real design. Note when the pressure turns yellow or red. **M**
3. Leave Fusion open for 15 to 20 minutes. Use it and Chrome in turns. Every 5 minutes: **M**
   - On yellow, AI must stay. After red for about 6 seconds, it must pause, and the status must say that blocklists and daily limits still work. Open a page of the blocklist to check that.
   - Note each time when AI pauses and resumes, and the color at that moment. It must never load on red, and at the earliest 60 seconds after red ended. After the second pause, 120 seconds, then 240.
   - While AI is paused on red, choose **Try again** once. Nothing may be loaded.
4. Close Fusion. Note how long it takes until AI works again, and whether the pressure was yellow or green. **M**
5. Copy `ai.log` from `~/Library/Application Support/ProjectEclipse`. It contains each start, pause and the free RAM, and nothing about pages.

Passed means: the Mac stayed usable, AI followed the rules above and came back by itself. Whether AI is there often enough next to Fusion is a result to write down, not a condition. One Mac does not show that 8 GB are enough in general.
