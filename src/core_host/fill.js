((origin,username,secret) => {
    const active = () => window === top && isSecureContext && location.origin === origin &&
        origin.startsWith('https://') && !document.hidden && document.hasFocus()
    if (!active()) return false
    function usable(el) {
        if (!el.isConnected || el.disabled || el.readOnly || el.closest('[inert], [hidden], fieldset[disabled]') ||
            !el.checkVisibility({opacityProperty:true, visibilityProperty:true, contentVisibilityAuto:true})) return false
        const box = el.getBoundingClientRect()
        return Math.min(innerWidth,box.right) - Math.max(0,box.left) >= 8 &&
            Math.min(innerHeight,box.bottom) - Math.max(0,box.top) >= 8
    }
    const passwords = () => [...document.querySelectorAll('input[type=password]')].filter(usable)
    const boxes = passwords()
    if (boxes.length !== 1) return false
    const pass = boxes[0], form = pass.form
    const safe = () => {
        if (!active() || !form || pass.form !== form || pass.type !== 'password' ||
            !usable(pass) || /\b(new-password|one-time-code|cc-\w+)\b/i.test(pass.autocomplete) ||
            form.method !== 'post' || typeof form.action !== 'string') return false
        try {
            const url = new URL(form.action, location.href)
            if (url.protocol !== 'https:' || url.origin !== origin || url.username || url.password) return false
            return ![...form.elements].some(el => el.hasAttribute('formaction') || el.hasAttribute('formmethod'))
        } catch { return false }
    }
    if (!safe()) return false
    const candidates = [...form.elements].filter(el => el instanceof HTMLInputElement &&
        ['email','text'].includes(el.type) && usable(el) &&
        (!el.autocomplete || /^(on|off|username|email)$/i.test(el.autocomplete)))
    const name = candidates.find(el => el.autocomplete === 'username') ||
        (candidates.length === 1 ? candidates[0] : null)
    function set(el,value) {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,value)
        el.dispatchEvent(new Event('input',{bubbles:true}))
    }
    if (name) set(name,username)
    // Input listeners may have replaced the form or changed where it submits.
    const current = passwords()
    if (current.length !== 1 || current[0] !== pass || !safe()) return false
    set(pass,secret)
    return true
})
