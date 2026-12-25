// The qvt fields where a finger points (qvt.touch): what is chosen from opens without the keyboard, which would cover half the page, and a
// field that is typed in asks for the keyboard it needs. The media query is answered here, since the page has a mouse.
spec({ server: false, timeout: 60 })

function mount(template, data, touch = true, setup = "") {
    const page = browser.newPage({viewport: {width: 390, height: 800}, settleAfterAction: false})
    page.setContent(`<!doctype html><html><head><link rel="stylesheet" href="/libs/quasar/quasar.prod.css"></head><body><div id="app"></div>
        <script>const media = window.matchMedia.bind(window); window.matchMedia = (query) => query === "(hover: none) and (pointer: coarse)" ? { matches: ${touch} } : media(query);</script>
        <script src="/libs/vue/vue.global.prod.js"></script><script src="/libs/quasar/quasar.umd.prod.js"></script>
        <script src="/js/MoquiLib.js"></script><script src="/js/MoquiL10n.js"></script><script src="/js/WebrootVue.qvt.js"></script><script>
        ${setup}
        const app = Vue.createApp({ data() { return ${JSON.stringify(data)}; }, template: ${JSON.stringify(template)} });
        app.use(Quasar); Object.keys(moqui.qvt.components).forEach((name) => app.component(name, moqui.qvt.components[name]));
        window.vm = app.mount("#app");</script></body></html>`)
    page.waitFor(() => !!document.querySelector("#app input"))
    return page
}
const list = (count) => "[" + Array.from({ length: count }, (_, i) => `{value:'${i}',label:'Choice ${i}'}`).join(",") + "]"
const mode = (page) => page.evaluate(() => document.activeElement.getAttribute("inputmode"))

feature("by touch a drop-down opens without the keyboard: a short list under it, a long one as a sheet whose field is typed in when touched", {
    expect() {
        const template = `<div><m-drop-down id="few" name="few" v-model="few" allow-empty :options="${list(4)}"></m-drop-down>
            <m-drop-down id="many" name="many" label="Many" v-model="many" allow-empty :options="${list(40)}"></m-drop-down></div>`
        const page = mount(template, { few: null, many: null })
        page.locator("label:has(#few) .q-field__native").click()
        page.waitFor(() => document.querySelectorAll(".q-menu .q-item").length === 4)
        assert.equal(mode(page), "none")
        page.locator(".q-menu").getByText("Choice 2", { exact: true }).click()
        page.waitFor(() => vm.few === "2")
        page.locator("label:has(#many) .q-field__native").click()
        page.waitFor(() => !!document.querySelector(".q-select__dialog input"))
        page.waitFor(() => !!document.activeElement.closest(".q-select__dialog"))
        assert.equal(mode(page), "none")
        page.locator(".q-select__dialog input").click()
        page.waitFor(() => document.activeElement.getAttribute("inputmode") !== "none")
        page.keyboard.type("37")
        page.waitFor(() => document.querySelectorAll(".q-select__dialog .q-item").length === 1)
        page.locator(".q-select__dialog .q-item").click()
        page.waitFor(() => vm.many === "37" && !document.querySelector(".q-select__dialog"))
        // with a mouse all is as it was: a menu under the field, and no word about the keyboard
        const desk = mount(template, { few: null, many: null }, false)
        desk.locator("label:has(#many) .q-field__native").click()
        desk.waitFor(() => !!document.querySelector(".q-menu .q-item"))
        assert.equal(mode(desk), null)
    },
})

feature("a field asks for the keyboard it needs, a date for none until it is touched again, and the paper clip of a file opens the chooser", {
    expect() {
        const page = mount(`<div><m-text-line id="money" name="money" v-model="a" inputmode="decimal"></m-text-line><m-text-line id="ssn" name="ssn" v-model="a" mask="###-##-####"></m-text-line>
            <m-text-line id="plain" name="plain" v-model="a"></m-text-line><m-date-time id="day" name="day" type="date" v-model="b"></m-date-time><m-file id="file" name="file" v-model="c"></m-file></div>`, { a: "", b: "", c: null })
        assert.deepEqual(page.evaluate(() => ["money", "ssn", "plain", "day"].map((id) => document.getElementById(id).getAttribute("inputmode"))), ["decimal", "numeric", null, "none"])
        page.locator("#day").click()
        page.waitFor(() => !!document.querySelector(".q-date"))
        assert.equal(mode(page), "none")
        sleep(200)   // a click on a label comes twice at once, which is one touch
        page.locator("#day").click()
        page.waitFor(() => document.getElementById("day").getAttribute("inputmode") === "numeric")
        page.evaluate(() => { window.opened = 0; const input = document.querySelector("input[type=file]"); input.click = () => { window.opened++; }; input.showPicker = input.click; return true })
        page.evaluate(() => { document.querySelector("button[aria-label='Choose a file']").click(); return true })
        page.waitFor(() => window.opened === 1)
    },
})

feature("a sheet closed before its answer came asks again the next time, without the keyboard, and one that waits for another field does not open", {
    expect() {
        const page = mount(`<div><m-drop-down id="slow" name="slow" v-model="fields.slow" allow-empty server-search :server-min-length="0" options-url="/slow" :options="[]" :fields="fields"></m-drop-down>
            <m-drop-down id="waits" name="waits" v-model="fields.waits" allow-empty options-url="/waits" :options="[]" :fields="fields" :depends-on="{country:'country'}"></m-drop-down></div>`,
            { fields: { slow: null, waits: null, country: null } }, true,
            `window.asked = 0; window.held = []; moqui.request = (url) => { window.asked++; return new Promise((resolve) => { held.push(() => resolve({ json: [{ value: "a", label: "Alder" }] })); }); };`)
        const open = () => page.locator("label:has(#slow) .q-field__native").click()
        page.locator("label:has(#waits) .q-field__native").click()
        sleep(300)
        assert.equal(page.evaluate(() => document.querySelectorAll(".q-select__dialog").length), 0)
        open()
        page.waitFor(() => !!document.querySelector(".q-select__dialog input") && window.asked >= 1)
        page.locator(".q-select__dialog input").click()
        page.waitFor(() => document.activeElement.getAttribute("inputmode") !== "none")
        page.locator(".q-select__dialog").getByText("Close", { exact: true }).click()
        page.waitFor(() => !document.querySelector(".q-select__dialog"))
        page.evaluate(() => { window.held.splice(0).forEach((answer) => answer()); window.before = window.asked; return true })
        sleep(200)
        open()
        // the field in the sheet has the focus once the sheet is drawn
        page.waitFor(() => !!document.activeElement.closest(".q-select__dialog"))
        assert.equal(mode(page), "none")
        page.waitFor(() => { window.held.splice(0).forEach((answer) => answer()); return document.querySelectorAll(".q-select__dialog .q-item").length === 1 })
    },
})
