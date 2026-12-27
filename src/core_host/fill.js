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
    const safeForm = form => {
        if (!active() || !form || form.method !== 'post' || typeof form.action !== 'string') return false
        try {
            const url = new URL(form.action, location.href)
            if (url.protocol !== 'https:' || url.origin !== origin || url.username || url.password) return false
            return ![...form.elements].some(el => el.hasAttribute('formaction') || el.hasAttribute('formmethod'))
        } catch { return false }
    }
    function set(el,value) {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,value)
        el.dispatchEvent(new Event('input',{bubbles:true}))
    }
    const passwords = () => [...document.querySelectorAll('input[type=password]')].filter(usable)
    const boxes = passwords()
    const isLogin = el => el instanceof HTMLInputElement && ['email','text'].includes(el.type) && usable(el)
    if (!boxes.length) {
        // Explicit username-only step. A subsequent password step requires
        // another user confirmation, even when the page changes synchronously.
        if (document.querySelectorAll('input[type=password]').length) return false
        const names = [...document.querySelectorAll('input')].filter(el=>isLogin(el) && el.autocomplete==='username')
        if (names.length!==1 || !safeForm(names[0].form)) return false
        set(names[0],username)
        return true
    }
    if (boxes.length !== 1) return false
    const pass = boxes[0], form = pass.form
    const safe = () => safeForm(form) && pass.form===form && pass.type==='password' &&
        usable(pass) && !/\b(new-password|one-time-code|cc-\w+)\b/i.test(pass.autocomplete)
    if (!safe()) return false
    const candidates = [...form.elements].filter(el => isLogin(el) &&
        (!el.autocomplete || /^(on|off|username|email)$/i.test(el.autocomplete)))
    const name = candidates.find(el => el.autocomplete === 'username') ||
        (candidates.length === 1 ? candidates[0] : null)
    if (name) set(name,username)
    // Input listeners may have replaced the form or changed where it submits.
    const current = passwords()
    if (current.length !== 1 || current[0] !== pass || !safe()) return false
    set(pass,secret)
    return true
})
