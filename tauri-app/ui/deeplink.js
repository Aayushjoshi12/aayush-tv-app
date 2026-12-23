/* v8 direct-open deep links + global-search ?q= (19 Dec 2026).
   Additive only: reads ?title= / ?channel= / ?guid= / ?feed= /
   ?mh=&ma= params and invokes each page's EXISTING handler
   (openMoviesMod / playChannel / Watch button / openFeed /
   episode card / stream Watch). No new player, search, endpoint
   or playback logic. Fails silently to the section view. */
(function () {
  "use strict";
  var q;
  try { q = new URLSearchParams(location.search); } catch (e) { return; }
  var page = (location.pathname.split("/").pop() || "").replace(/\.html$/, "");
  function norm(s) {
    /* Transliterate letters NFD cannot decompose (same map as
       streams.html), then keep ALL Unicode letters/numbers —
       non-Latin team/title names must not normalise to "" and
       silently bail. \p{M} keeps combining vowel signs. */
    return String(s == null ? "" : s)
      .replace(/[øØ]/g, "o").replace(/[æÆ]/g, "ae")
      .replace(/[œŒ]/g, "oe").replace(/[ðÐđĐ]/g, "d")
      .replace(/[þÞ]/g, "th").replace(/[łŁ]/g, "l")
      .replace(/[ßẞ]/g, "ss").replace(/ı/g, "i")
      .replace(/[ŋŊ]/g, "n").replace(/[ħĦ]/g, "h")
      .replace(/[ŧŦ]/g, "t")
      .toLowerCase()
      .normalize("NFD").replace(/[\u0300-\u036f]/g, "")
      .replace(/[^\p{L}\p{M}\p{N}]+/gu, " ").trim();
  }
  /* Shell pause/resume (index.html posts these when leaving /
     entering a section): pause every <video> here, forward to
     child frames (scoreboard -> streams -> player), and set a
     flag that stops any pending deeplink auto-click. Resume
     only clears the flag — playback stays user-controlled.
     Registered before the per-page branches so it works with
     no deep-link params at all. */
  var paused = false;
  window.addEventListener("message", function (e) {
    if (e.origin !== location.origin) return;
    var type = typeof e.data === "string" ? e.data
      : (e.data && e.data.type);
    /* Live Sports modal Watch: jump this streams frame to that
       match via the mh/ma/ml matcher below (reload only when the
       target differs from the current params). */
    if (type === "aatv-stream-search" && page === "streams") {
      var mh2 = cap(e.data.mh, 80), ma2 = cap(e.data.ma, 80),
          ml2 = cap(e.data.ml, 80);
      if (!mh2 || !ma2) return;
      if (typeof window.__aatvJumpToMatch === "function") {
        window.__aatvJumpToMatch(mh2, ma2, ml2); return;
      }
      location.replace("streams.html?embed=1&sv=33&mh=" +
        encodeURIComponent(mh2) + "&ma=" + encodeURIComponent(ma2) +
        (ml2 ? "&ml=" + encodeURIComponent(ml2) : ""));
      return;
    }
    if (type !== "aayush:pause" && type !== "aayush:resume") return;
    paused = type === "aayush:pause";
    if (paused) {
      try {
        document.querySelectorAll("video").forEach(function (v) {
          try { v.pause(); } catch (err) {}
        });
      } catch (err) {}
    }
    try {
      document.querySelectorAll("iframe").forEach(function (f) {
        try { f.contentWindow.postMessage(type, "*"); } catch (err) {}
      });
    } catch (err) {}
  });
  function poll(fn, ms, max) {
    var n = 0;
    (function tick() {
      var done = false;
      try { done = !!fn(); } catch (e) { done = true; }
      if (done || ++n > (max || 60)) return;
      setTimeout(tick, ms || 400);
    })();
  }
  function cap(v, n) { return String(v || "").slice(0, n || 160); }
  function escSel(v) {
    return window.CSS && CSS.escape ? CSS.escape(v)
      : String(v).replace(/["\\]/g, "\\$&");
  }

  /* Global search handoff (19 Dec): ?q= routes into the
     section's own search box, exactly as if typed there. */
  var gq = cap(q.get("q"), 120);
  if (gq) {
    var qInput = { movies: "search", entertainment: "search",
                   channels: "search", streams: "streamSearch",
                   scoreboard: "hq" }[page];
    if (qInput) {
      poll(function () {
        var inp = document.getElementById(qInput);
        if (!inp) return false;
        inp.value = gq;
        inp.dispatchEvent(new Event("input", { bubbles: true }));
        /* Streams search opens a suggestion dropdown on input;
           the routed view should show filtered results, not it. */
        if (page === "streams") {
          try { document.dispatchEvent(new Event("aatv:ss-hide")); } catch (e) {}
          var drop = document.getElementById("streamDrop");
          if (drop) { drop.innerHTML = ""; drop.style.display = "none"; }
          inp.setAttribute("aria-expanded", "false");
        }
        return true;
      }, 300, 40);
    }
  }

  if (page === "movies") {
    var title = cap(q.get("title"));
    if (!title) return;
    poll(function () {
      if (typeof window.openMoviesMod !== "function") return false;
      window.openMoviesMod({
        title: title,
        year: cap(q.get("year"), 8),
        poster: cap(q.get("poster"), 500) || null,
        series: q.get("type") === "series"
      });
      /* Same direct-open pattern as the Movies hero Play button:
         detail + player/server sheet, not detail alone. */
      if (typeof window.watchTitle === "function") window.watchTitle();
      return true;
    });
    return;
  }

  if (page === "channels") {
    var cid = cap(q.get("channel"), 40), cname = cap(q.get("name"));
    if (!cid && !cname) return;
    var ctries = 0;
    poll(function () {
      if (paused || document.visibilityState !== "visible") return false;
      ctries++;
      var card = cid && document.querySelector('.card[data-id="' + escSel(cid) + '"]');
      if (card) { card.scrollIntoView({ block: "center" }); card.click(); return true; }
      /* Wait for the channel entry to load (progressive merges)
         before calling playChannel, so premium/indie entries
         carry their source data. allChannels is a lexical global. */
      try {
        var entry = (typeof allChannels !== "undefined" && allChannels || [])
          .flatMap(function (c) { return c.variants || [c]; })
          .filter(function (c) { return String(c.id) === String(cid); })[0];
        if (entry && typeof window.playChannel === "function") {
          window.playChannel(entry.id, entry.name);
          return true;
        }
      } catch (e) {}
      if (ctries > 50 && cid && typeof window.playChannel === "function") {
        window.playChannel(cid, cname || "Channel");
        return true;
      }
      if (cname && (!cid || ctries > 50)) {
        var cards = document.querySelectorAll(".card[data-name]");
        if (norm(cname)) for (var i = 0; i < cards.length; i++)
          if (norm(cards[i].getAttribute("data-name")) === norm(cname)) { cards[i].click(); return true; }
      }
      return false;
    });
    return;
  }

  if (page === "entertainment") {
    var guid = cap(q.get("guid"), 80), show = cap(q.get("show"));
    if (!guid && !show) return;
    var tries = 0;
    var injected = false;
    poll(function () {
      if (paused || document.visibilityState !== "visible") return false;
      tries++;
      var card = guid && document.querySelector('.card[data-guid="' + escSel(guid) + '"]');
      if (!card && show && !guid) {
        var cards = document.querySelectorAll(".card[data-guid] .show");
        if (norm(show)) for (var i = 0; i < cards.length; i++)
          if (norm(cards[i].textContent) === norm(show)) { card = cards[i].closest(".card"); break; }
      }
      if (card) {
        var watch = card.querySelector(".watch:not([disabled])");
        if (watch) {
          if (injected) { var inp0 = document.getElementById("search"); if (inp0) { inp0.value = ""; inp0.dispatchEvent(new Event("input", { bubbles: true })); } }
          card.scrollIntoView({ block: "center" }); watch.click(); return true;
        }
        /* Playability still checking: wait, then open the show page
           for that exact episode rather than doing nothing. */
        if (tries > 45) { card.scrollIntoView({ block: "center" }); card.click(); return true; }
        return false;
      }
      if (tries > 25 && show && !guid) {
        var input = document.getElementById("search");
        if (input && input.value !== show) {
          input.value = show; injected = true;
          input.dispatchEvent(new Event("input", { bubbles: true }));
        }
      }
      if (tries >= 70 && injected) {
        var inp2 = document.getElementById("search");
        if (inp2) { inp2.value = ""; inp2.dispatchEvent(new Event("input", { bubbles: true })); }
      }
      return false;
    }, 400, 70);
    return;
  }


  if (page === "india") {
    var ep = cap(q.get("title"));
    if (!ep) return;
    poll(function () {
      if (!norm(ep)) return true; /* non-Latin title: never guess first card */
      var names = document.querySelectorAll(".ep-card .name"), best = null;
      for (var i = 0; i < names.length; i++) {
        if (norm(names[i].textContent) === norm(ep)) { best = names[i]; break; }
        if (!best && norm(names[i].textContent).indexOf(norm(ep)) !== -1) best = names[i];
      }
      if (!best) return false;
      var card = best.closest(".ep-card");
      card.scrollIntoView({ block: "center" });
      card.click();
      return true;
    });
    return;
  }

  if (page === "scoreboard") {
    var mh = cap(q.get("mh"), 80), ma = cap(q.get("ma"), 80), ml = cap(q.get("ml"), 80);
    if (!mh || !ma || q.get("game")) return;
    /* Live Streams moved to its own section (18 Dec 2026):
       old Live Sports mh links land there instead. */
    var qq = "mh=" + encodeURIComponent(mh) + "&ma=" + encodeURIComponent(ma) +
             (ml ? "&ml=" + encodeURIComponent(ml) : "");
    if (window.parent !== window) {
      try { window.parent.postMessage({ type: "aatv-nav", view: "streams", query: qq }, location.origin); return; } catch (e) {}
    }
    location.replace("streams.html?" + qq);
    return;
  }

  if (page === "streams") {
   var jumpGen = 0;
   window.__aatvJumpToMatch = function (sh, sa, sl) {
    sh = cap(sh, 80); sa = cap(sa, 80); sl = cap(sl, 80);
    if (!sh || !sa) return;
    var gen = ++jumpGen;
    var nh = norm(sh), na = norm(sa), nl = norm(sl);
    if (!nh || !na) return;
    /* Qualifier guard: a Women/II/B/U21/Reserves card must never
       satisfy a query that lacks that qualifier (and vice versa
       the exact/substring test below already fails). */
    var QUAL = { women: 1, woman: 1, female: 1, ladies: 1, ii: 1,
      iii: 1, a: 1, b: 1, lions: 1, xi: 1, u14: 1, u15: 1,
      u16: 1, u17: 1, u18: 1, u19: 1, u20: 1, u21: 1, u23: 1,
      reserve: 1, reserves: 1, youth: 1, academy: 1 };
    function quals(n) {
      return n.split(" ").filter(function (w) { return QUAL[w]; });
    }
    function sideScore(query, cand) {
      if (!query || !cand) return 0;
      var cq = quals(cand), qq = quals(query);
      /* Both directions: "South Africa" must not match the
         "South Africa A" card, and an "… A / Lions / Women"
         query must not fall back to the main team. */
      for (var i = 0; i < cq.length; i++)
        if (qq.indexOf(cq[i]) === -1) return 0;
      for (var j = 0; j < qq.length; j++)
        if (cq.indexOf(qq[j]) === -1) return 0;
      if (cand === query) return 3; /* exact */
      if (cand.indexOf(query) !== -1 || query.indexOf(cand) !== -1)
        return 1; /* substring */
      return 0;
    }
    /* Collect ALL hits and rank: exact pair first, league (ml)
       breaks ties. A substring-only best is used only when it is
       the unique best — an ambiguous substring never auto-opens
       the wrong match; polling continues until it resolves. */
    function findBest() {
      var cards = document.querySelectorAll("#streamsGames .game, .game");
      var hits = [];
      for (var i = 0; i < cards.length; i++) {
        var teams = cards[i].querySelectorAll(".g-team");
        if (teams.length < 2) continue;
        var t0 = norm(teams[0].textContent),
            t1 = norm(teams[1].textContent);
        var pair = Math.max(
          Math.min(sideScore(nh, t0), sideScore(na, t1)) ?
            sideScore(nh, t0) + sideScore(na, t1) : 0,
          Math.min(sideScore(na, t0), sideScore(nh, t1)) ?
            sideScore(na, t0) + sideScore(nh, t1) : 0);
        if (!pair) continue;
        var leagueEl = cards[i].querySelector(".g-league span, .g-league");
        var league = leagueEl ? norm(leagueEl.textContent) : "";
        var leagueScore = !nl ? 0 :
          league === nl ? 2 :
          (league && (league.indexOf(nl) !== -1 ||
                      nl.indexOf(league) !== -1)) ? 1 : 0;
        hits.push({ card: cards[i], pair: pair, league: leagueScore,
                    open: liveWatch(cards[i]) ? 1 : 0, idx: i });
      }
      if (!hits.length) return null;
      /* Exact pair first; among equals a currently-open server
         beats a future/scheduled card for the same teams (next
         day's session must not shadow today's live stream). */
      hits.sort(function (a, b) {
        return b.pair - a.pair || b.open - a.open ||
               b.league - a.league || a.idx - b.idx;
      });
      var best = hits[0];
      if (best.pair < 6 && hits.length > 1 &&
          hits[1].pair === best.pair && hits[1].open === best.open &&
          hits[1].league === best.league)
        return null; /* ambiguous substring: keep waiting */
      return best;
    }
    function liveWatch(card) {
      var watch = card.querySelector("a.watch-inline");
      if (!watch) return null;
      /* "Watch — opens soon" is not a live link yet: keep polling
         until the real live Watch appears. */
      if (card.getAttribute("data-soon") === "1") return null;
      if (/opens/i.test(watch.textContent || "")) return null;
      return watch;
    }
    function closeDropdown() {
      try { document.dispatchEvent(new Event("aatv:ss-hide")); } catch (e) {}
      var drop = document.getElementById("streamDrop");
      if (drop) { drop.innerHTML = ""; drop.style.display = "none"; }
      var input = document.getElementById("streamSearch");
      if (input) input.setAttribute("aria-expanded", "false");
    }
    var searched = false, opened = false, injected = sh + " " + sa,
        scrolledId = null, unfiltered = false, refiltered = false,
        jumpStart = Date.now(), soonSince = 0;
    var deadline = Date.now() + 60000, gatedMs = 0;
    /* After settling on a future-only card, re-apply the outline
       if a list rebuild (poll/score merge) replaces the node.
       Stops when the user clears/types over our search. */
    function keepHighlight() {
      var until = Date.now() + 120000;
      (function again() {
        if (gen !== jumpGen || Date.now() > until) return;
        var inp = document.getElementById("streamSearch");
        if (!inp || inp.value !== injected) return;
        var b = findBest();
        if (b && b.card.style.outline.indexOf("solid") === -1) {
          b.card.style.outline = "2px solid #ff5252";
          b.card.style.outlineOffset = "2px";
        }
        closeDropdown();
        setTimeout(again, 1500);
      })();
    }
    (function tick() {
      if (opened || gen !== jumpGen) return;
      var gated = paused || document.visibilityState !== "visible";
      if (Date.now() > deadline) {
        /* Timeout: NEVER silently drop to the generic list.
           Keep our search/filter so the user sees the exact
           teams they asked for (or an honest no-match), only
           the dropdown closes. */
        closeDropdown();
        return;
      }
      try {
        var input2 = document.getElementById("streamSearch");
        if (input2 && !searched) {
          searched = true;
          input2.value = injected; /* never "vs": search matches every word */
          input2.dispatchEvent(new Event("input", { bubbles: true }));
        }
        var best = findBest();
        if (!best && searched && !unfiltered && Date.now() - jumpStart > 25000) {
          /* Only now may the filter be hiding a name variant.
             Earlier unfiltering was the round-2 bug: the freeze
             fix loads streams in pages (first 120, rest merged
             in background) and a future card (SA vs England at
             offset 135) had not arrived at 3s — clearing the
             search then left the generic first-12 list, where
             the target never renders. Keep the filter until the
             background page has had time to land (15s fetch
             timeout after the first page). */
          unfiltered = true;
          var inp = document.getElementById("streamSearch");
          if (inp && inp.value === injected) {
            inp.value = "";
            inp.dispatchEvent(new Event("input", { bubbles: true }));
          }
          closeDropdown();
        }
        if (best && unfiltered && !refiltered) {
          /* Found after unfiltering: restore the exact search so
             the settled view is filtered to this match, never
             the generic list. If the filter then hides it (name
             variant), refiltered stops the loop and the next
             unfilter/highlight settles unfiltered. */
          refiltered = true; unfiltered = false;
          jumpStart = Date.now() - 20000; /* retry unfilter in 5s if hidden */
          var inp3 = document.getElementById("streamSearch");
          if (inp3) {
            inp3.value = injected;
            inp3.dispatchEvent(new Event("input", { bubbles: true }));
          }
          closeDropdown();
          setTimeout(tick, 500);
          return;
        }
        if (best) {
          var bid = best.card.getAttribute("data-id") || best.card.textContent;
          if (scrolledId !== bid) {
            scrolledId = bid;
            best.card.scrollIntoView({ behavior: "smooth", block: "center" });
          }
          best.card.style.outline = "2px solid #ff5252";
          best.card.style.outlineOffset = "2px";
          closeDropdown(); /* async search may reopen it; close again */
          if (input2 && document.activeElement === input2) input2.blur();
          var watch = liveWatch(best.card);
          if (!watch) {
            /* Future/scheduled only (or no server yet): keep
               polling briefly in case an open exact card loads
               late, then settle on the highlighted card with its
               honest opens time — search/filter stays, nothing
               autoplays, no 45s spin then silent unfilter. */
            if (!soonSince) soonSince = Date.now();
            if (Date.now() - soonSince > 15000) {
              opened = true; closeDropdown(); keepHighlight(); return;
            }
          } else soonSince = 0;
          if (watch && !gated) {
            opened = true;
            /* Open that match's player directly, in place (the tap
               on the homepage/modal was the intent; a new tab would
               be popup-blocked after the async load). Re-query the
               card at click time — the node captured now may be
               detached by a re-render during the 700ms delay — and
               re-check the pause/visibility gate before clicking. */
            setTimeout(function () {
              if (paused || document.visibilityState !== "visible") {
                opened = false; tick(); return;
              }
              var again = findBest();
              var w2 = again && liveWatch(again.card);
              if (!w2) { opened = false; tick(); return; }
              closeDropdown();
              var inp2 = document.getElementById("streamSearch");
              if (inp2 && inp2.value === injected) {
                inp2.value = "";
                inp2.dispatchEvent(new Event("input", { bubbles: true }));
                closeDropdown();
              }
              try {
                w2.removeAttribute("target");
                /* In-place player: hide stream.html chrome. */
                var href = w2.getAttribute("href") || "";
                if (/^stream\.html(\?|$)/.test(href) &&
                    href.indexOf("embed=") === -1)
                  w2.setAttribute("href", href +
                    (href.indexOf("?") === -1 ? "?" : "&") + "embed=1");
                w2.click();
              } catch (e) {}
            }, 700);
            return;
          }
        }
      } catch (e) {}
      /* While hidden/paused the auto-click is gated; don't burn
         the 45s budget then (capped, so it cannot poll forever). */
      if (gated && gatedMs < 300000) { deadline += 500; gatedMs += 500; }
      setTimeout(tick, 500);
    })();
   };
   if (q.get("mh") && q.get("ma"))
     window.__aatvJumpToMatch(q.get("mh"), q.get("ma"), q.get("ml"));
   return;
  }
})();
