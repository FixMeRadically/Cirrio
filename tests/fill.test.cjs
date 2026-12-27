const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const script = new vm.Script(fs.readFileSync('src/core_host/fill.js','utf8'))
const origin = 'https://login.example'
function attempt(options = {}) {
  class Field {
    constructor(type) {
      this.type = type
      this.offsetWidth = this.offsetHeight = 32
      this.isConnected = true
    }
    set value(value) { this.text = value }
    closest() { return null }
    hasAttribute(attr) { return options.override === attr }
    dispatchEvent() { if (this === name) options.mutate?.(password) }
  }
  const name = new Field('email')
  const password = new Field('password')
  password.form = {method: options.method || "post", action: options.action || origin, elements: [name,password]}
  password.autocomplete = options.autocomplete
  const window = {}
  const fill = script.runInNewContext({
    isSecureContext: !options.insecure, getComputedStyle: () => ({visibility: 'visible'}),
    window, top: options.nested ? {} : window, location: {origin,href: origin+'/'},
    document: {
      hasFocus: () => !options.hidden,
      querySelectorAll: () => options.multiple ? [password,password] : [password],
    }, HTMLInputElement: Field, URL, Event,
  })
  const ok = fill(options.target || origin, 'test', 'synthetic')
  return [ok, name.text, password.text]
}
test('Заполнение только по подтверждённому адресу одиночной формы входа', () => {
  assert.deepEqual(attempt(), [true, 'test', 'synthetic'])
  for (const options of [{method:'get'},{insecure:true},{override:'formaction'},
    {override:'formmethod'},{action:'http://login.example/'},{nested:true},{hidden:true},{multiple:true},
    {autocomplete:'new-password'},{target:origin+':8080'},{action:'https://other.example/'}])
    assert.deepEqual(attempt(options), [false, undefined, undefined])
})
test('Проверка формы повторяется после события ввода логина', () => {
  for (const mutate of [
    p => {p.type = 'text'}, p => {p.isConnected = false}, p => {p.form.method = 'get'},
    p => {p.form.action = 'https://other.example/'}, p => {p.readOnly = true},
  ]) assert.deepEqual(attempt({mutate}), [false,'test',undefined])
})
