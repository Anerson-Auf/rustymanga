(() => {
    if (location.origin !== "https://com-x.life" || location.pathname !== __REQUEST_PATH__
        || location.search || location.hash) return null;
    const root = document.createElement("div");
    root.id = "dle-content";
    function add(parent, tag, cls, text) {
        const el = document.createElement(tag);
        el.className = cls;
        el.textContent = text || "";
        parent.append(el);
        return el;
    }
    function cover(parent, img) {
        const src = img?.dataset.src || img?.getAttribute("src") || img?.dataset.original;
        if (src) add(parent, "img", "").setAttribute("src", src);
    }
    if (location.pathname.startsWith("/search/")) {
        for (const card of document.querySelectorAll("#dle-content .readed, #dle-content a.poster")) {
            const link = card.querySelector(".readed__title a") || card;
            const title = card.querySelector(".readed__title a,.poster__title");
            if (!title || !link.href) continue;
            const entry = add(root, "a", "poster");
            entry.href = link.href;
            add(entry, "span", "poster__title", title.textContent);
            cover(entry, card.querySelector("img"));
        }
        for (const a of document.querySelectorAll("a[rel=next],.pagination__pages a,.pagination a")) {
            add(add(root, "div", "pagination"), "a", "", a.textContent).rel = a.rel;
        }
        if (document.querySelector(".not-found,.message-info__content")) add(root,"div","not-found");
        return root.outerHTML;
    }
    const title = document.querySelector(".page__header h1");
    if (title) add(add(root, "div", "page__header"), "h1", "", title.textContent);
    add(root, "p", "page__text", document.querySelector(".page__text,[itemprop=description]")?.textContent);
    cover(add(root, "div", "page__poster"), document.querySelector(".page__poster img"));
    const tags = add(root, "div", "page__tags");
    for (const tag of document.querySelectorAll(".page__tags a")) add(tags, "a", "", tag.textContent);
    const data = window.__DATA__;
    const chapters = Array.isArray(data?.chapters)
        ? data.chapters.map(({id, title, number}) => ({id, title, number})) : [];
    return root.outerHTML + "window.__DATA__ = " + JSON.stringify({news_id: data?.news_id, chapters});
})()
