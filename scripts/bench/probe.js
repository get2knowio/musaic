/*
 * The in-page probe of the Library benchmark (scripts/bench/README.md). The
 * same file measures every version, so it uses only what all of them have:
 * `[data-album-id]` links, the search field, the `GET /api/albums` request and
 * the scrolling ancestor of the first entry.
 *
 * The runner serves it from a copy of the built UI with
 * `<script src="/probe.js" data-view="rows|tiles">` ahead of the app's module
 * script. It writes no preference: the view is set through the address.
 * Samples go to the shell's selftest control, or, in a browser, to the
 * automation's `__benchSink`.
 */
(function () {
  "use strict";

  // Frames from the first album to the last, and again back. The step is the
  // list's height divided by this (never under 600 px), the same for every
  // frame: at 10,000 albums drawn all at once a smaller step runs for hours.
  var SCROLL_FRAMES = 200;
  var SEARCH_EDITS = 100;
  var BODY_LIMIT = 900000; // characters; the control's cap is 1 MiB

  var view = document.currentScript.getAttribute("data-view") === "rows" ? "rows" : "tiles";
  var started = performance.now();
  var nativeFetch = window.fetch.bind(window);
  var peak = 0;
  var dirty = false;
  var albumsReadAt = null;
  var firstEntryAt = null;
  var collection = 0; // albums in the collection, from the first answer
  var queue = Promise.resolve();

  performance.setResourceTimingBufferSize(200000);

  function post(sample) {
    queue = queue.then(function () {
      if (window.__benchSink) return window.__benchSink(sample);
      return nativeFetch("/__musaic/selftest/bench-sample", { method: "POST", body: JSON.stringify(sample) });
    });
    return queue;
  }

  function emit(measure, value, unit) {
    if (!Array.isArray(value)) return post({ measure: measure, value: value, unit: unit });
    // Parts of one long array are joined again by the summariser.
    var parts = Math.max(1, Math.ceil(JSON.stringify(value).length / BODY_LIMIT));
    var size = Math.ceil(value.length / parts);
    for (var i = 0; i < parts; i++) {
      post({ measure: measure, values: value.slice(i * size, (i + 1) * size), unit: unit });
    }
    return queue;
  }

  function fail(error) {
    emit("probe_error", String((error && error.stack) || error), "text");
  }
  window.addEventListener("error", function (e) {
    fail(e.message);
  });

  // Before the app's script runs: what an earlier launch left under this address.
  var stored = [];
  try {
    stored = Object.keys(window.localStorage).filter(function (k) {
      return k.indexOf("mm.") === 0;
    });
  } catch (e) {
    fail(e);
  }
  emit("stored_keys", stored, "keys");

  history.replaceState(null, "", view === "rows" ? "/library?view=list" : "/library");

  window.fetch = function (input, init) {
    var url = new URL(typeof input === "string" ? input : input.url || String(input), location.href);
    var method = (init && init.method) || "GET";
    // The app scans a folder it has not scanned since it started, and applies
    // the results one album at a time, which at 10,000 albums holds the page
    // for many minutes in either version and would swamp every measure of the
    // list. The config dir was scanned when it was made, so the page is told
    // that the scan is done and none is started (README.md).
    if (method === "GET" && url.pathname === "/api/scan/status") {
      return Promise.resolve(new Response(JSON.stringify({ status: "done" }), {
        headers: { "Content-Type": "application/json" },
      }));
    }
    var answer = nativeFetch(input, init);
    if (albumsReadAt === null && method === "GET" && url.pathname === "/api/albums") {
      // The app gets the body after the mark is set, so the mark cannot fall
      // behind the drawing it starts the clock for.
      return answer.then(function (response) {
        return response.arrayBuffer().then(function (body) {
          if (albumsReadAt === null) albumsReadAt = performance.now();
          collection = collection || JSON.parse(new TextDecoder().decode(body)).count;
          return new Response(body, { status: response.status, statusText: response.statusText, headers: response.headers });
        });
      });
    }
    return answer;
  };

  new MutationObserver(function () {
    dirty = true;
    if (firstEntryAt === null && document.querySelector("[data-album-id]")) firstEntryAt = performance.now();
  }).observe(document.documentElement, { childList: true, subtree: true });

  function countLinks() {
    if (!dirty) return;
    dirty = false;
    peak = Math.max(peak, document.querySelectorAll("[data-album-id]").length);
  }
  (function watch() {
    countLinks();
    requestAnimationFrame(watch);
  })();

  function frame() {
    return new Promise(function (resolve) {
      requestAnimationFrame(resolve);
    });
  }
  function frames(n) {
    return n <= 0 ? Promise.resolve() : frame().then(function () {
      return frames(n - 1);
    });
  }
  function sleep(ms) {
    return new Promise(function (resolve) {
      setTimeout(resolve, ms);
    });
  }
  async function until(condition, what, ms) {
    var end = performance.now() + (ms || 600000);
    while (!condition()) {
      if (performance.now() > end) throw new Error("timed out waiting for " + what);
      await sleep(50);
    }
  }

  async function firstAlbums() {
    await until(function () {
      return albumsReadAt !== null && firstEntryAt !== null;
    }, "the first albums");
    await frames(2);
    await emit("first_albums_ms", performance.now() - albumsReadAt, "ms");
  }

  /** Let the page settle before scrolling and typing. */
  async function settled() {
    var changed = performance.now();
    var observer = new MutationObserver(function () {
      changed = performance.now();
    });
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    await until(function () {
      return performance.now() - changed > 2000;
    }, "a quiet page", 120000);
    observer.disconnect();
    await emit("scroll_wait_ms", performance.now() - started, "ms");
  }

  function scroller() {
    var el = document.querySelector("[data-album-id]").parentElement;
    while (el && !/(auto|scroll)/.test(getComputedStyle(el).overflowY)) el = el.parentElement;
    if (!el) throw new Error("no scrolling ancestor");
    return el;
  }

  function inView(list) {
    var box = list.getBoundingClientRect();
    return Array.prototype.filter.call(list.querySelectorAll("[data-album-id]"), function (link) {
      var r = link.getBoundingClientRect();
      return r.height > 0 && r.bottom > box.top && r.top < box.bottom;
    });
  }

  async function travel(list, direction, step, intervals) {
    var last = await frame();
    for (;;) {
      var max = list.scrollHeight - list.clientHeight;
      var next = Math.max(0, Math.min(max, list.scrollTop + direction * step));
      list.scrollTop = next;
      var now = await frame();
      intervals.push(now - last);
      last = now;
      if (direction > 0 ? list.scrollTop >= max - 1 : list.scrollTop <= 0) return;
    }
  }

  function coverEntries() {
    return performance.getEntriesByType("resource").filter(function (e) {
      return /\/api\/albums\/[^/]+\/cover/.test(e.name);
    });
  }

  async function scroll() {
    var list = scroller();
    var intervals = [];
    list.scrollTop = 0;
    await frames(3);
    var from = performance.now();
    var step = Math.max(600, Math.ceil((list.scrollHeight - list.clientHeight) / SCROLL_FRAMES));
    await travel(list, 1, step, intervals);
    await frames(3);
    var bottom = inView(list);
    var lastId = bottom.length ? bottom[bottom.length - 1].getAttribute("data-album-id") : null;
    await travel(list, -1, step, intervals);
    var to = performance.now();
    await frames(3);
    var top = inView(list);
    var firstId = top.length ? top[0].getAttribute("data-album-id") : null;
    await sleep(3000); // entries appear once a request has finished
    var covers = coverEntries();
    await emit("scroll_frame_ms", intervals, "ms");
    await emit("scroll_reached", [lastId, firstId], "ids");
    await emit("cover_requests", [
      covers.filter(function (e) { return e.startTime >= from && e.startTime <= to; }).length,
      covers.filter(function (e) { return e.responseEnd >= from && e.responseEnd <= to; }).length,
    ], "count");
  }

  /**
   * A fixed list of edits for a collection of `albums` (the generator's names:
   * 25 albums to an artist): one artist, one album, then everything again. Each
   * one changes what the list shows.
   */
  function queries(albums) {
    var artists = Math.max(2, Math.ceil(albums / 25));
    var out = [];
    for (var i = 1; out.length < SEARCH_EDITS; i++) {
      out.push("artist " + String((i * 11) % (artists - 1) + 2).padStart(3, "0"));
      out.push("album " + String((i * 307) % (albums - 1) + 1).padStart(5, "0"));
      out.push("");
    }
    return out.slice(0, SEARCH_EDITS);
  }

  async function search() {
    var input = document.querySelector('input[type="search"]');
    var list = scroller();
    var setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    var times = [];
    for (var q of queries(collection)) {
      var changed = null;
      var observer = new MutationObserver(function () {
        if (changed === null) changed = performance.now();
      });
      observer.observe(list, { childList: true, subtree: true, characterData: true });
      var from = performance.now();
      setValue.call(input, q);
      input.dispatchEvent(new Event("input", { bubbles: true }));
      var end = from + 20000;
      while (changed === null && performance.now() < end) await sleep(0);
      observer.disconnect();
      if (changed === null) {
        times.push(null); // the list did not change
      } else {
        await frames(2);
        times.push(performance.now() - from);
      }
      await frames(2);
    }
    await emit("search_paint_ms", times, "ms");
  }

  async function run() {
    await firstAlbums();
    await emit("user_agent", navigator.userAgent, "text");
    await emit("viewport", [window.innerWidth, window.innerHeight], "px");
    await settled();
    await scroll();
    await search();
    countLinks();
    await emit("peak_links", peak, "count");
    await emit("done", true, "flag");
  }

  run().catch(function (e) {
    fail(e);
    emit("done", false, "flag");
  });
})();
