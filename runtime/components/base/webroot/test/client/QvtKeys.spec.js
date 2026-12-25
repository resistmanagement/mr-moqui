// Keys of the qvt widgets, with Vue and Quasar in the page and real key events. Was js/qvt-keys-browser.test.js.
spec({ server: false, timeout: 60 })

const states = "[{value:'AL',label:'Alabama'},{value:'AK',label:'Alaska'},{value:'AZ',label:'Arizona'}]"

function mount(template, data, setup = "") {
    const page = browser.newPage({viewport: {width: 1200, height: 900}, settleAfterAction: false})
    page.setContent(`<!doctype html><html><head>
        <link rel="stylesheet" href="/libs/quasar/quasar.prod.css">
        </head><body><div id="app"></div>
        <script src="/libs/vue/vue.global.prod.js"></script>
        <script src="/libs/quasar/quasar.umd.prod.js"></script>
        <script src="/js/MoquiLib.js"></script>
        <script src="/js/MoquiL10n.js"></script>
        <script src="/js/WebrootVue.qvt.js"></script>
        <script>
        ${setup}
        const app = Vue.createApp({ data() { return ${JSON.stringify(data)}; }, template: ${JSON.stringify(template)} });
        app.use(Quasar);
        Object.keys(moqui.qvt.components).forEach((name) => app.component(name, moqui.qvt.components[name]));
        window.vm = app.mount("#app");
        window.lastKey = null;
        document.addEventListener("keydown", (event) => { window.lastKey = { key: event.key, prevented: event.defaultPrevented }; });
        </script></body></html>`)
    page.waitFor(() => document.querySelector("#app input"))
    return page
}

function focusAt(page, index) {
    page.evaluate((index) => document.querySelectorAll("#app input")[index].focus(), index)
}

feature("an m-drop-down takes the typed match on a quick ENTER or TAB, and TAB moves on", {
    expect() {
        const page = mount(`<div><m-drop-down id="one" name="one" v-model="one" allow-empty :options="${states}"></m-drop-down>
            <m-drop-down id="two" name="two" v-model="two" allow-empty :options="${states}"></m-drop-down><input id="next"></div>`, { one: null, two: null })
        focusAt(page, 0)
        page.keyboard.type("Ariz")
        page.keyboard.press("Enter")
        page.waitFor(() => window.vm.one === "AZ")
        const afterEnter = page.evaluate(() => window.vm.one)
        focusAt(page, 1)
        page.keyboard.type("Alas")
        page.keyboard.press("Tab")
        page.waitFor(() => window.vm.two === "AK" && document.activeElement.id === "next")
        const afterTab = page.evaluate(() => ({ value: window.vm.two, focus: document.activeElement.id }))
        focusAt(page, 0)
        page.keyboard.type("Alab")
        // a pause after typing: the slow ENTER takes the match the search found
        page.getByRole("option", {name:"Alabama", exact:true}).waitFor()
        page.keyboard.press("Enter")
        page.waitFor(() => window.vm.one === "AL")
        const slowEnter = page.evaluate(() => window.vm.one)
        assert.equal(afterEnter, "AZ")
        assert.equal(afterTab.value, "AK")
        assert.equal(afterTab.focus, "next")
        assert.equal(slowEnter, "AL")
    },
})

feature("date keys step an m-date-time input; its q-date and q-time keep their own keys", {
    expect() {
        const page = mount(`<div><m-date-time id="day" name="day" type="date" v-model="day"></m-date-time>
            <m-date-time id="stamp" name="stamp" type="timestamp" label="From" v-model="stamp" :minute-step="15"></m-date-time>
            <m-date-time id="at" name="at" type="time" v-model="at"></m-date-time></div>`, { day: "2026-01-31", stamp: "2026-10-25 23:50", at: "" })
        const press = (index, key) => { focusAt(page, index); page.keyboard.press(key) }
        press(0, "m")
        const m = page.evaluate(() => window.vm.day)
        press(0, "Shift+Y")
        const shiftY = page.evaluate(() => window.vm.day)
        press(0, "ArrowUp")
        const up = page.evaluate(() => window.vm.day)
        press(0, "w")
        const w = page.evaluate(() => window.vm.day)
        press(0, "Control+d")
        const ctrlD = page.evaluate(() => [window.vm.day, window.lastKey.prevented])
        press(0, "h")
        const hOnDate = page.evaluate(() => window.vm.day)
        press(1, "i")
        const i = page.evaluate(() => window.vm.stamp)
        press(1, "Shift+H")
        const shiftH = page.evaluate(() => window.vm.stamp)
        press(2, "d")
        // d is not a time key, so the handler does not take it. A real key is then typed into Quasar's mask,
        // which a synthetic keydown never did; the model stays empty or the mask, not a clock time.
        const dOnEmptyTime = page.evaluate(() => window.vm.at)
        press(2, "t")
        const tTime = page.evaluate(() => /^\d\d:\d\d$/.test(window.vm.at))
        assert.equal(m, "2026-02-28")
        assert.equal(shiftY, "2025-02-28")
        assert.equal(up, "2025-03-01")
        assert.equal(w, "2025-03-08")
        assert.deepEqual(ctrlD, ["2025-03-08", false])
        assert.equal(hOnDate, "2025-03-08")
        assert.equal(i, "2026-10-26 00:05")
        assert.equal(shiftH, "2026-10-25 23:05")
        assert.ok(dOnEmptyTime === "" || dOnEmptyTime === "__:__", dOnEmptyTime)
        assert.equal(tTime, true)
        // timestamp is the XML schema's valid default; both picker buttons retain native keyboard and popup focus.
        assert.equal(page.getByRole("button", {name:"Choose date for From",exact:true}).count(), 1)
        assert.equal(page.getByRole("button", {name:"Choose time for From",exact:true}).count(), 1)
        assert.equal(page.getByRole("button", {name:"Choose time for day",exact:true}).count(), 0)
        assert.equal(page.getByRole("button", {name:"Choose date for at",exact:true}).count(), 0)
        const dateButton = page.getByRole("button", {name:"Choose date for From",exact:true})
        dateButton.press("Enter")
        page.waitFor(() => !!document.querySelector(".q-date"))
        page.keyboard.press("Escape")
        page.waitFor(() => !document.querySelector(".q-date") && document.activeElement.getAttribute("aria-label") === "Choose date for From")
        const timeButton = page.getByRole("button", {name:"Choose time for From",exact:true})
        timeButton.press("Space")
        page.waitFor(() => !!document.querySelector(".q-time"))
        page.keyboard.press("Escape")
        page.waitFor(() => !document.querySelector(".q-time") && document.activeElement.getAttribute("aria-label") === "Choose time for From")
        assert.equal(page.evaluate(() => window.vm.stamp), shiftH, "opening and cancelling either picker leaves the timestamp unchanged")
    },
})

feature("a drop-down in a list's filter chip is a list to tick: several values, a search, keys, and one value as radio buttons", {
    expect() {
        const eight = "[{value:'AL',label:'Alabama'},{value:'AK',label:'Alaska'},{value:'AZ',label:'Arizona'},{value:'AR',label:'Arkansas'}," +
            "{value:'CA',label:'California'},{value:'CO',label:'Colorado'},{value:'CT',label:'Connecticut'},{value:'DE',label:'Delaware'}]"
        // the list toolbar (m-flow-toolbar) provides mFlowPop to the fields in its chips; this stands in for it
        const page = mount(`<div><test-flow-pop><m-drop-down id="many" name="many" v-model="many" multiple :options="${eight}"></m-drop-down></test-flow-pop>
            <test-flow-pop><m-drop-down id="one" name="one" v-model="one" allow-empty :options="${states}"></m-drop-down></test-flow-pop></div>`,
            { many: null, one: null },
            `moqui.qvt.components["test-flow-pop"] = { provide() { return { mFlowPop: true }; }, template: "<div><slot></slot></div>" };`)
        const item = (list, n) => `#${list} .m-select-list-item:nth-child(${n})`
        page.locator(item("many", 1)).click()
        page.locator(item("many", 3)).click()
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AL", "AZ"], "each tick adds its value")
        page.locator(item("many", 1)).click()
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AZ"], "a second tick takes the value away")
        assert.equal(page.evaluate(() => document.querySelectorAll("#many .m-select-list-item--on").length), 1, "the chosen row is marked")
        page.locator("#many input").fill("alas")
        page.waitFor(() => Array.from(document.querySelectorAll("#many .m-select-list-item")).map((el) => el.textContent.trim()).join() === "Arizona,Alaska")
        page.locator("#many input").press("ArrowDown")
        page.keyboard.press("ArrowDown")
        page.keyboard.press(" ")
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AZ", "AK"], "ARROW DOWN from the search reaches the list, SPACE ticks")
        page.keyboard.press("Enter")
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AZ"], "ENTER on a row ticks it too, and does not apply the filter")
        page.locator("#many input").press("Enter")
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AZ", "AK"], "ENTER in the search ticks the one option it found")
        page.locator("#many input").fill("zzz")
        page.locator("#many input").press("Enter")
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AZ", "AK"], "and takes nothing away when it found none")
        assert.equal(page.evaluate(() => document.querySelector("#one .m-select-list-search")), null, "a short list has no search")
        assert.equal(page.evaluate(() => document.querySelectorAll("#one .q-radio").length), 3, "one value is chosen with radio buttons")
        page.locator(item("one", 2)).click()
        assert.equal(page.evaluate(() => window.vm.one), "AK")
        page.locator(item("one", 3)).click()
        assert.equal(page.evaluate(() => window.vm.one), "AZ", "a choice replaces the last")
        page.locator(item("one", 3)).click()
        assert.equal(page.evaluate(() => window.vm.one), null, "clicking the chosen one again clears it")
    },
})

feature("a list's filter stays open through its operators and values, its chip says a change at once, and the list drawn again keeps it", {
    expect() {
        const letters = "[{value:'A',label:'Alpha',color:'teal'},{value:'B',label:'Beta',color:'pink'},{value:'C',label:'Gamma'},{value:'D',label:'Delta'}]"
        const filters = `[{name:'tag',title:'Tags',kind:'set',ops:true,look:'tags',given:given,values:[]},{name:'name',title:'Name',kind:'text',ops:true,given:given,values:[]},
            {name:'due',title:'Due',kind:'date',ops:true,given:given,values:[]},{name:'net',title:'Net',kind:'number',ops:true,given:given,values:[]}]`
        // a stand-in for the list: its form says what it asks for, and redraw() is the answer to the last of it, with a form of its own
        const page = mount(`<div><input id="other"><test-flow-form v-for="drawn in [answers]" :key="drawn" v-slot="{ fields, given }"><div class="m-flow-list"><m-flow-toolbar form-id="test" :filters="${filters}">
                <template v-slot:f_tag><m-drop-down id="tag" name="tag" v-model="fields.tag" multiple :options="${letters}"></m-drop-down></template></m-flow-toolbar></div></test-flow-form></div>`, { answers: 0 },
            `window.asked = [];
            const last = () => moqui.deepCopy(window.asked.length ? window.asked[window.asked.length - 1].fields : {});
            moqui.qvt.components["test-flow-form"] = { provide() { return { mForm: this }; }, data() { return { fields: last(), given: last() }; }, template: '<div><slot :fields="fields" :given="given"></slot></div>',
                methods: { submitGo(again) { window.asked.push({ again, fields: moqui.deepCopy(this.fields) }); } } };`)
        const seen = () => page.evaluate(() => ({ open: document.querySelectorAll(".m-flow-pop").length, op: (document.querySelector(".m-flow-pop .m-flow-op-name") || {}).textContent, at: document.activeElement.dataset.k || "",
            chips: Array.from(document.querySelectorAll(".m-flow-chip")).map((chip) => Array.from(chip.querySelectorAll(".m-flow-chip-title, .m-flow-chip-op, .m-flow-chip-text, .m-flow-pill-text")).map((el) => el.textContent.trim()).join(" ")) }))
        const asked = (count) => { page.waitFor((count) => window.asked.length === count, { arg: count }); return page.evaluate(() => window.asked[window.asked.length - 1]) }
        const answer = () => { page.evaluate(() => { window.vm.answers++; return true }); page.waitFor(() => !!document.querySelector(".m-flow-toolbar")) }
        const add = (nth) => { page.locator(".m-flow-toolbar .m-flow-tbtn").last().click(); page.locator(".m-flow-filterlist .q-item").nth(nth).click(); page.waitFor(() => !!document.querySelector(".m-flow-pop")) }
        const choose = (op) => { page.locator(".m-flow-pop .m-flow-op").click(); page.locator(`.m-flow-opmenu [data-op=${op}]`).click(); page.waitFor(() => !document.querySelector(".m-flow-opmenu")) }

        add(0) // Tags
        choose("none")
        assert.equal(seen().open, 1, "the operator's list goes and the filter stays")
        assert.equal(seen().op, "None of")
        page.locator(".m-flow-pop .m-select-list-item").first().click()
        assert.deepEqual(seen().chips, ["Tags: none of Alpha"], "the chip has the value by name before the list's answer")
        let sent = asked(1)
        assert.deepEqual([Array.from(sent.fields.tag), sent.fields.tag_not, sent.again], [["A"], "Y", false])
        answer()
        assert.deepEqual([seen().open, seen().op, seen().chips.join()], [1, "None of", "Tags: none of Alpha"], "the list drawn again keeps the filter open")
        page.locator(".m-flow-pop .m-select-list-item").nth(1).click()
        page.locator(".m-flow-pop .m-flow-op").click()
        page.waitFor(() => !!document.querySelector(".m-flow-opmenu"))
        assert.equal(asked(2).again, true, "another change of the open filter takes the last one's place in the browser's history")
        answer()
        page.waitFor(() => document.querySelectorAll(".m-flow-opmenu").length === 1 && document.querySelectorAll(".m-flow-pop").length === 1)
        page.locator(".m-flow-opmenu [data-op=none]").click()
        page.waitFor(() => !document.querySelector(".m-flow-opmenu"))
        assert.equal(seen().open, 1, "the operators open as the answer came are still there to choose from")
        page.keyboard.press("Escape")
        page.waitFor(() => !document.querySelector(".m-flow-pop"))
        page.locator(".m-flow-pill-x").first().click()
        assert.deepEqual(seen().chips, ["Tags: none of Beta"])
        assert.equal(seen().open, 0, "a value taken off its chip opens nothing")
        assert.deepEqual(Array.from(asked(3).fields.tag), ["B"])
        answer()

        add(1) // Name
        page.keyboard.type("ma")
        asked(4)
        page.keyboard.type("r")
        answer()
        page.waitFor(() => document.activeElement.dataset.k === "in")
        assert.equal(page.evaluate(() => document.activeElement.value), "mar", "what was typed while the answer was on its way is still there, and the cursor")
        assert.equal(asked(5).fields.name, "mar")
        page.keyboard.press("Enter")
        page.waitFor(() => !document.querySelector(".m-flow-pop"))
        answer()

        add(3) // Net
        choose("between")
        page.locator(".m-flow-numbers input").first().fill("many")
        page.waitFor(() => !!document.querySelector(".m-flow-fault"))
        assert.equal(page.evaluate(() => window.asked.length), 5, "a word where a number goes asks for nothing")
        page.locator(".m-flow-numbers input").first().fill("10")
        assert.equal(asked(6).fields.net_from, "10")
        answer()
        assert.equal(seen().op, "Between", "one number is not At least while the filter is open")
        page.locator(".m-flow-numbers input").nth(1).fill("2500")
        asked(7)
        assert.equal(seen().chips[2], "Net: 10 \u2013 2,500")
        answer()
        page.keyboard.press("Escape")
        page.waitFor(() => !document.querySelector(".m-flow-pop"))

        add(2) // Due
        choose("between")
        page.locator(".m-dcal-day").nth(9).click()
        page.locator(".m-dcal-day").nth(19).click()
        page.waitFor(() => { const { fields } = window.asked[window.asked.length - 1]; return /-10$/.test(fields.due_from) && /-20$/.test(fields.due_thru) })
        assert.equal(seen().open, 1, "two clicks are the first and the last day, and the filter stays")
        page.locator(".m-flow-chip-x").last().click()
        assert.equal(seen().chips.length, 3, "a chip goes at once")
        page.waitFor(() => window.asked[window.asked.length - 1].fields.due_from === undefined)
    },
})

feature("a drop-down that takes several shows a check box on each option and Clear selected, and plain values with an x", {
    expect() {
        const page = mount(`<div><m-drop-down id="many" name="many" v-model="many" multiple :options="${states}"></m-drop-down></div>`, { many: ["AK"] })
        page.locator("#many").click()
        page.getByRole("option", { name: "Alabama" }).click()
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AK", "AL"])
        assert.equal(page.evaluate(() => document.querySelectorAll(".m-select-menu .q-checkbox").length), 3, "each option has a check box")
        assert.equal(page.evaluate(() => Array.from(document.querySelectorAll(".m-select-val")).map((v) => Array.from(v.childNodes).filter((n) => n.nodeType === 3).map((n) => n.textContent).join("").trim()).join("|")), "Alaska|Alabama", "each value is its plain label (its text, beside the x)")
        page.evaluate(() => { document.querySelector(".m-select-val .m-select-val-x").click(); return true })
        assert.deepEqual(page.evaluate(() => Array.from(window.vm.many || [])), ["AL"], "the x takes its value away")
        page.getByRole("button", { name: "Clear selected" }).click()
        page.waitFor(() => !window.vm.many || window.vm.many.length === 0)
    },
})

feature("remote choices retain a selection through form renders and search pages, and clear it for changed dependencies", {
    expect() {
        const page = mount(`<div><m-drop-down id="remote" name="remote" v-model="fields.one" allow-empty server-search :server-min-length="0"
            options-url="/choices" :options="[]" :fields="fields" :depends-on="{organization:'organization'}"></m-drop-down>
            <input id="reason" v-model="fields.reason"><input id="organization" v-model="fields.organization">
            <m-form ref="refusedForm" action="/ui099-refused" :fields-initial="{recipients:[]}" v-slot="form">
                <m-drop-down id="multiple-remote" name="recipients" label="Recipients" v-model="form.fields.recipients" multiple server-search
                    :server-min-length="0" options-url="/choices" :options="[]"></m-drop-down>
                <q-btn id="submit-recipients" type="submit" label="Submit recipients"></q-btn>
            </m-form></div>`,
            { fields: { one: null, reason: "", organization: "first" }, loading: 0, appRootPath: "", moquiSessionToken: "fixture-token" },
            `moqui.request = (url, init) => Promise.resolve({json: String(init.params.term || '').includes('Z') ? [{value:'Z',label:'Zebra'}] : [{value:'A',label:'Alpha'}]});
            window.recipientPosts=[];window.recipientAnswer=null;
            const originalFetch=window.fetch;
            window.fetch=(url,init)=>{
                if(String(url)!=='/ui099-refused')return originalFetch(url,init);
                recipientPosts.push(init.body.getAll('recipients'));
                return Promise.resolve(new Response(JSON.stringify({errors:['Fixture refused; selection must remain']}),{headers:{'Content-Type':'application/json'}}));
            };
            moqui.notifyMessages=()=>true;
            moqui.formAnswered=(_form,answer)=>{window.recipientAnswer=answer;};`)
        page.evaluate(()=>{window.vm.getCsrfToken=()=>{};return true})
        page.locator("#remote").fill("Zebra")
        page.getByRole("option", {name:"Zebra",exact:true}).click()
        page.locator("#reason").fill("Reviewed selection")
        page.waitFor(()=>window.vm.fields.one === "Z")
        page.locator("#remote").fill("Alpha")
        page.getByRole("option", {name:"Alpha",exact:true}).waitFor()
        assert.equal(page.evaluate(()=>window.vm.fields.one),"Z")
        page.locator("#organization").fill("second")
        page.waitFor(()=>window.vm.fields.one === null)
        page.keyboard.press("Escape")

        // A multiple selection must be visible before submit, after a parent render, and after a refused save.
        const chipLabel = () => page.evaluate(()=>{
            // a value chosen in a drop-down that takes several shows as plain text with a small x (m-select-val), not a chip
            const chip=document.querySelector('#multiple-remote').closest('.q-field').querySelector('.m-select-val');
            return chip && chip.getBoundingClientRect().width>0 ? chip.textContent : '';
        })
        page.locator("#multiple-remote").fill("Zebra")
        page.getByRole("option", {name:"Zebra",exact:true}).click()
        page.keyboard.press("Escape")
        assert.ok(chipLabel().includes("Zebra"), "the selected label is visible before submission")
        assert.deepEqual(page.evaluate(()=>Array.from(document.querySelector('select[name="recipients"]').selectedOptions,option=>option.value)),["Z"])
        page.locator("#reason").fill("Reviewed both selections")
        assert.ok(chipLabel().includes("Zebra"), "an empty seed options array from the parent does not hide the selected label")
        page.locator("#submit-recipients").click()
        page.waitFor(()=>window.recipientAnswer && window.recipientAnswer.ok === false)
        assert.deepEqual(page.evaluate(()=>window.recipientPosts),[["Z"]], "the form posts the selected ID, not its label")
        assert.deepEqual(page.evaluate(()=>Array.from(window.vm.$refs.refusedForm.fields.recipients)),["Z"])
        assert.ok(chipLabel().includes("Zebra"), "a refused save retains the visible selected label")
        page.getByRole("button", {name:"Clear",exact:true}).press("Enter")
        page.waitFor(()=>!window.vm.$refs.refusedForm.fields.recipients || window.vm.$refs.refusedForm.fields.recipients.length === 0)
        assert.equal(chipLabel(), "", "clearing removes the visible selection")
    },
})

// Big-Reviews1 4.4 (Q14): a server search that may not be empty took the first row of any answer as its value, so opening
// a picker, or typing and leaving, chose a record nobody picked. With the new form defaults (qvt.formDefaultsV2, in force
// since the 4.3 sweep) only the one row an empty term answers is taken; the old answers still take the first.
feature("opening a server-search picker chooses nothing with the new form defaults, and the first row with the old", {
    expect() {
        const picker = (v2) => mount(`<div><m-drop-down id="pick" name="pick" v-model="fields.pick" server-search :server-min-length="0"
            options-url="/choices" :options="[]"></m-drop-down><m-drop-down id="only" name="only" v-model="fields.only" server-search
            :server-min-length="0" options-url="/one" :options="[]"></m-drop-down><m-drop-down id="bare" name="bare" v-model="fields.bare"
            allow-empty server-search options-url="/bare" :options="[]"></m-drop-down></div>`, { fields: { pick: null, only: null, bare: null } },
            `moqui.qvt.formDefaultsV2 = ${v2}; window.asked = [];
            moqui.request = (url, init) => (window.asked.push(url), Promise.resolve({json: url === '/one' || url === '/bare' ? [{value:'O',label:'Only'}]
                : String(init.params.term || '').includes('Z') ? [{value:'Z',label:'Zebra'}] : [{value:'A',label:'Alpha'},{value:'B',label:'Beta'}]}));`)
        const old = picker(false)
        // the list asks as it opens or not at all: by the time its menu shows it would have
        old.locator("#bare").click()
        old.waitFor(() => document.querySelector(".q-menu"))
        assert.ok(!old.evaluate(() => window.asked.includes("/bare")), "with no server-min-length the old default waits for a letter")
        old.keyboard.press("Escape")
        old.waitFor(() => !document.querySelector(".q-menu"))
        old.locator("#pick").click()
        old.getByRole("option", {name:"Alpha",exact:true}).waitFor()
        assert.equal(old.evaluate(() => window.vm.fields.pick), "A", "the old answers take the first row on opening")

        const page = picker(true)
        page.locator("#pick").click()
        page.getByRole("option", {name:"Beta",exact:true}).waitFor()
        assert.equal(page.evaluate(() => window.vm.fields.pick), null, "opening chooses nothing")
        page.locator("#pick").fill("Zebra")
        page.getByRole("option", {name:"Zebra",exact:true}).waitFor()
        assert.equal(page.evaluate(() => window.vm.fields.pick), null, "one row for a typed term is not taken either")
        page.keyboard.press("Escape")
        page.locator("#only").click()
        page.waitFor(() => window.vm.fields.only === "O")
        page.keyboard.press("Escape")
        // with no server-min-length the new default, 0, searches as the list opens
        page.locator("#bare").click()
        page.waitFor(() => window.asked.includes("/bare"))
    },
})
