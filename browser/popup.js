const statusLine = document.querySelector('#status');
const send = document.querySelector('button');
async function inspect() {
  const [tab] = await chrome.tabs.query({active:true, currentWindow:true});
  if (!tab?.url || !/^https:\/\/(?:mangabuff\.ru|remanga\.org|mangalib\.me|slashlib\.me|readmanga\.me|com-x\.life)\//.test(tab.url)) {
    statusLine.textContent = 'Откройте главу на поддерживаемом сайте.';
    return;
  }
  const [{result}] = await chrome.scripting.executeScript({target:{tabId:tab.id}, func:collectChapter});
  if (!result?.pages.length) {
    statusLine.textContent = 'Страниц не видно. Проверьте доступ на сайте и откройте главу в режиме ленты.';
    return;
  }
  statusLine.textContent = new URL(result.chapter).hostname + ' · Найдено страниц — ' + result.pages.length;
  send.disabled = false;
  send.onclick = async () => {
    send.disabled = true;
    try {
      const reply = await chrome.runtime.sendNativeMessage('org.rustymanga.reader', result);
      statusLine.textContent = reply.message;
      send.disabled = !!reply.ok;
      if (reply.ok) send.textContent = 'Передано';
    } catch {
      statusLine.textContent = 'Не найдено подключение. Установите RustyManga для Windows и запустите её.';
      send.disabled = false;
    }
  };
}
inspect().catch(() => { statusLine.textContent = 'Не удалось прочитать вкладку. Обновите страницу и попробуйте снова.'; });
