const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const crypto = require('node:crypto');
const test = require('node:test');
const extension = require('../browser/manifest.json');
const host = require('./windows/browser-host.json');
const source = fs.readFileSync(require.resolve('../browser/reader.js'), 'utf8');

test('only the unpacked extension can connect', () => {
  const id = crypto.createHash('sha256').update(Buffer.from(extension.key, 'base64')).digest('hex')
    .slice(0,32).replace(/./g, c => String.fromCharCode(97+parseInt(c,16)));
  assert.deepEqual(host.allowed_origins, ['chrome-extension://'+id+'/']);
  assert.deepEqual(extension.permissions, ['activeTab','scripting','nativeMessaging']);
  assert.equal(extension.host_permissions, undefined);
});

function collect(href, links) {
  const nodes=links.map(src=>({tagName:'IMG', dataset:{src}, closest:()=>false}));
  return vm.runInNewContext(source+'\ncollectChapter()', {URL,location:{href},document:{querySelectorAll:()=>nodes}});
}
test('only chapter and unique HTTPS image addresses are sent', () => {
  const chapter='https://mangabuff.ru/manga/title/1/17';
  const page='https://c3.mangabuff.ru/img2/chapters/title/1/17/1.jpg';
  const result=collect(chapter+'?session=ignored#position',[page,page,'data:image/foo',page+'?access_token=x']);
  assert.deepEqual(JSON.parse(JSON.stringify(result)),{chapter,pages:[page]});
  assert.equal(collect(chapter.replace('.ru','.ru.invalid'),[page]),null);
  assert.equal(collect('https://mangabuff.ru/login',[page]),null);
});
test('SlashLib links preserve the chapter and translator across site redirects', () => {
  const page = 'https://img3.cdnlibs.org/chapters/test/1.jpg';
  for (const host of ['v2.shlib.life', 'v2.slashlib.me', 'slashlib.me']) {
    const chapter = 'https://' + host + '/ru/test/read/v1/c17?bid=42';
    const result = collect(chapter, [page, 'https://img3.cdnlibs.org/other.jpg']);
    assert.deepEqual(JSON.parse(JSON.stringify(result)), {chapter, pages: [page]});
    assert.equal(collect(chapter.replace(host, host + '.fake'), [page]), null);
  }
});
test('preserve translator selection without exporting unrelated query parameters',()=>{
  const chapter='https://mangalib.me/ru/title/read/v1/c17?bid=42';
  assert.equal(collect(chapter+'&other=x',[]).chapter,chapter);
});
