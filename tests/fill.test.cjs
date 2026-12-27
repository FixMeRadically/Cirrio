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
    checkVisibility(opts) { return !opts.opacityProperty || !this.transparent }
    getBoundingClientRect() {
      const left = this.outside ? -200 : 10
      return {left, right:left+100, top:10, bottom:42}
    }
    closest() { return null }
    hasAttribute(attr) { return options.override === attr }
    dispatchEvent() { if (this === name) options.mutate?.(password) }
  }
  const name = new Field('email')
  const password = new Field('password')
  password.transparent = options.transparent
  password.outside = options.outside
  name.autocomplete = options.nameHint || 'username'
  password.form = {method: options.method || "post", action: options.action || origin, elements: [name,password]}
  name.form=password.form
  if(options.firstStep)name.form.elements=[name]
  password.autocomplete = options.autocomplete
  const window = {}
  const fill = script.runInNewContext({
    isSecureContext: !options.insecure, getComputedStyle: () => ({visibility: 'visible'}),
    window, innerWidth:800, innerHeight:600, top: options.nested ? {} : window, location: {origin,href: origin+'/'},
    document: {
      hasFocus: () => !options.hidden,
      querySelectorAll: selector => options.firstStep ? (selector==='input' ? [name] : []) : options.multiple ? [password,password] : [password],
    }, HTMLInputElement: Field, URL, Event,
  })
  const ok = fill(options.target || origin, 'test', 'synthetic')
  return [ok, name.text, password.text]
}
test('Отдельное подтверждение для шага логина, запрет заполнения второго фактора',()=>{
  assert.deepEqual(attempt({firstStep:true}),[true,'test',undefined])
  for(const opt of [{nameHint:'one-time-code'},{method:'get'},{hidden:true},{action:'https://other.example/'}])
    assert.deepEqual(attempt({firstStep:true,...opt}),[false,undefined,undefined])
})
test('Заполнение только по подтверждённому адресу одиночной формы входа', () => {
  assert.deepEqual(attempt(), [true, 'test', 'synthetic'])
  for (const options of [{method:'get'},{insecure:true},{override:'formaction'},
    {override:'formmethod'},{action:'http://login.example/'},{nested:true},{hidden:true},{multiple:true},
    {autocomplete:'new-password'},{target:origin+':8080'},{action:'https://other.example/'}])
    assert.deepEqual(attempt(options), [false, undefined, undefined])
})
test('Проверка формы повторяется после события ввода логина', () => {
  for (const mutate of [
    p => {p.transparent = true}, p => {p.outside = true},
    p => {p.type = 'text'}, p => {p.isConnected = false}, p => {p.form.method = 'get'},
    p => {p.form.action = 'https://other.example/'}, p => {p.readOnly = true},
  ]) assert.deepEqual(attempt({mutate}), [false,'test',undefined])
})
test('Скрытые пароли и поля одноразового кода не заполняются', () => {
  for (const options of [{transparent:true},{outside:true},{autocomplete:'one-time-code'}])
    assert.deepEqual(attempt(options), [false,undefined,undefined])
  assert.deepEqual(attempt({nameHint:'one-time-code'}), [true,undefined,'synthetic'])
})
