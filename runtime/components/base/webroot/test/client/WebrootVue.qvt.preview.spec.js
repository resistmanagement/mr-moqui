// The shell's quick answers to a click: the target screen asked for beside its menu data (moqui.screenAhead) and the look of a
// screen seen before shown at once while it loads (moqui.screenPreview). Offline: pages open at https://moqui.test.
// Run: ./moq test-client webroot --offline --spec WebrootVue.qvt.preview
spec({ server: false, timeout: 60 })

const page_ = () => {
    const page = browser.newPage()
    page.setContent(`<!doctype html><html><head></head><body><div id="page"><div class="screen"><h5 id="title">Jobs</h5>
            <input id="find" name="workEffortName" autofocus tabindex="1"><script>window.ran = (window.ran || 0) + 1</script>
            <span id="rows">20 rows</span></div></div>
        <script src="/libs/vue/vue.global.prod.js"></script><script src="/libs/quasar/quasar.umd.prod.js"></script>
        <script src="/js/MoquiLib.js"></script><script src="/js/WebrootVue.qvt.js"></script></body></html>`)
    page.waitFor(() => !!(window.moqui && moqui.screenPreview && moqui.screenAhead))
    return page
}

// A look is kept for a URL and shown over the page, inert and with no ids, names or scripts, and the page's own elements are hidden
// under it; end() takes it away and the page is as it was. A form answered (clear) drops every look, so no older one shows.
feature("a screen seen before shows at once as an inert look, and ends or is dropped as it should", {
    expect() {
        const page = page_()
        const out = page.evaluate(() => {
            const p = moqui.screenPreview, el = document.getElementById("page")
            const result = {}
            // automation's browser: off, so a test never reads a look
            result.offInAutomation = p.enabled === false
            p.keep("/qapps/plete/Workflow/Jobs", el)
            result.keptWhenOff = p.show("/qapps/plete/Workflow/Jobs", el)
            p.enabled = true
            p.keep("/qapps/plete/Workflow/Jobs", el)
            document.getElementById("rows").textContent = "Accounts"
            result.shown = p.show("/qapps/plete/Workflow/Jobs", el)
            const layer = el.querySelector(".m-screen-preview")
            result.layer = !!layer && layer.inert === true && layer.getAttribute("aria-hidden") === "true"
            result.lookText = layer ? layer.textContent.replace(/\s+/g, " ").trim() : null
            result.noIds = layer ? layer.querySelectorAll("[id], [name], [autofocus], [tabindex], script").length : null
            result.previewing = el.classList.contains("m-previewing")
            result.pageHidden = getComputedStyle(el.querySelector(".screen")).visibility
            result.unknown = p.show("/qapps/plete/Clients/Accounts", el)
            result.afterUnknown = el.querySelectorAll(".m-screen-preview").length
            p.show("/qapps/plete/Workflow/Jobs", el)
            p.end()
            result.ended = el.querySelectorAll(".m-screen-preview").length === 0 && !el.classList.contains("m-previewing")
            result.pageVisible = getComputedStyle(el.querySelector(".screen")).visibility
            // no look is kept while one shows: the page under it is not the screen it would name
            p.show("/qapps/plete/Workflow/Jobs", el)
            p.keep("/qapps/plete/Workflow/Tasks", el)
            result.keptWhileShown = p.shots.get("/qapps/plete/Workflow/Tasks") != null
            p.end()
            p.clear()
            result.afterClear = p.show("/qapps/plete/Workflow/Jobs", el)
            p.keep("/qapps/plete/Workflow/Jobs", el)
            p.drop("/qapps/plete/Workflow/Jobs")
            result.afterDrop = p.show("/qapps/plete/Workflow/Jobs", el)
            result.ran = window.ran
            return result
        })
        assert.deepEqual(out, { offInAutomation: true, keptWhenOff: false, shown: true, layer: true, lookText: "Jobs 20 rows", noIds: 0,
            previewing: true, pageHidden: "hidden", unknown: false, afterUnknown: 0, ended: true, pageVisible: "visible",
            keptWhileShown: false, afterClear: false, afterDrop: false, ran: 1 })
    },
})

// A look that nothing ends goes after LIMIT_MS, so a screen that never answers does not stay dimmed behind an old look.
feature("a look that nothing ends goes by itself", {
    expect() {
        const page = page_()
        page.evaluate(() => {
            const p = moqui.screenPreview, el = document.getElementById("page")
            p.enabled = true
            p.LIMIT_MS = 50
            p.keep("/qapps/a", el)
            return p.show("/qapps/a", el)
        })
        page.waitFor(() => document.querySelectorAll(".m-screen-preview").length === 0)
        assert.equal(page.evaluate(() => moqui.screenPreview.shown === null && !document.getElementById("page").classList.contains("m-previewing")), true)
    },
})

// The request asked ahead is taken once, only for the same URL and headers, and not when it is older than AGE_MS; drop aborts it.
feature("a screen asked for ahead is taken once, for the same request only", {
    expect() {
        const page = page_()
        const out = page.evaluate(() => {
            const a = moqui.screenAhead, result = {}
            a.learn("/qapps/plete/Workflow/Jobs", { path: "/apps/plete/Workflow/Jobs", extraPath: "", renderModes: ["qvt"] })
            result.known = a.targetOf("/qapps/plete/Workflow/Jobs").path
            result.unknown = a.targetOf("/qapps/plete/Clients/Accounts")
            const ask = (url, key, at) => { const controller = new AbortController(); a.pending = { url, key, promise: Promise.resolve("x"), controller, at: at || Date.now() }; return controller }
            ask("/apps/plete/Workflow/Jobs.qvt", "k1")
            result.otherKey = a.take("/apps/plete/Workflow/Jobs.qvt", "k2")
            result.otherUrl = a.take("/apps/plete/Workflow/Tasks.qvt", "k1")
            result.taken = !!a.take("/apps/plete/Workflow/Jobs.qvt", "k1")
            result.again = a.take("/apps/plete/Workflow/Jobs.qvt", "k1")
            const old = ask("/apps/plete/Workflow/Jobs.qvt", "k1", Date.now() - a.AGE_MS - 1)
            result.stale = a.take("/apps/plete/Workflow/Jobs.qvt", "k1")
            result.staleAborted = old.signal.aborted
            const dropped = ask("/apps/plete/Workflow/Jobs.qvt", "k1")
            a.drop()
            result.dropped = dropped.signal.aborted && a.pending === null
            return result
        })
        assert.deepEqual(out, { known: "/apps/plete/Workflow/Jobs", unknown: null, otherKey: null, otherUrl: null, taken: true, again: null,
            stale: null, staleAborted: true, dropped: true })
    },
})

// A Show more link (keep-scroll) keeps the page's scroll place and that of the box around it: setUrl leaves them for its URL only,
// and once the screen is drawn again (here a box made anew in the same place, its scroll back at the top) they are put back.
feature("a link that keeps the scroll place puts the page and its box back after the screen is drawn", {
    expect() {
        const page = page_()
        const out = page.evaluate(() => {
            const k = moqui.keepScroll, result = {}
            const box = document.createElement("div")
            box.id = "box"
            box.style.cssText = "height:100px;overflow:auto"
            box.innerHTML = '<div style="height:1000px"></div><a id="more" href="/qapps/plete/Workflow/Jobs?more=a:100">Show more</a>'
            document.getElementById("page").appendChild(box)
            document.body.appendChild(Object.assign(document.createElement("div"), { style: "height:3000px" }))
            box.scrollTop = 400
            document.scrollingElement.scrollTop = 700
            k.take(document.getElementById("more"), "/qapps/plete/Workflow/Jobs?more=a:100")
            result.keeping = k.keeping("/qapps/plete/Workflow/Jobs?more=a:100")
            result.otherUrl = k.keeping("/qapps/plete/Workflow/Tasks")
            // the screen drawn again: a new box in the same place, the page at its top
            const fresh = box.cloneNode(true)
            box.replaceWith(fresh)
            fresh.scrollTop = 0
            document.scrollingElement.scrollTop = 0
            k.put()
            result.page = document.scrollingElement.scrollTop
            result.box = document.getElementById("box").scrollTop
            result.after = k.keeping("/qapps/plete/Workflow/Jobs?more=a:100")
            k.take(document.getElementById("more"), "/x")
            k.saved.at = Date.now() - 10001
            result.stale = k.keeping("/x")
            return result
        })
        assert.deepEqual(out, { keeping: true, otherUrl: false, page: 700, box: 400, after: false, stale: false })
    },
})
