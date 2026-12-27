((origin,username,secret) => {
    if (window !== top || location.origin !== origin || !document.hasFocus()) return false
    const boxes = [...document.querySelectorAll('input[type=password]')].filter(el =>
        el.offsetWidth && el.offsetHeight && !el.disabled && !el.readOnly)
    if (boxes.length !== 1) return false
    const pass = boxes[0], form = pass.form
    if (!form || pass.autocomplete === 'new-password' ||
        new URL(form.action, location.href).origin !== origin) return false
    const name = [...form.elements].find(el => el instanceof HTMLInputElement &&
        ['email','text'].includes(el.type) && el.offsetWidth && !el.disabled && !el.readOnly)
    function set(el,value) {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,value)
        el.dispatchEvent(new Event('input',{bubbles:true}))
    }
    if (name) set(name,username)
    if (!pass.isConnected || pass.form !== form || location.origin !== origin) return false
    set(pass,secret)
    return true
})
