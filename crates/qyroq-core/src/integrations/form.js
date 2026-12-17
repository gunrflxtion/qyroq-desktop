(selector, text, verify) => {
    const editable = 'input, textarea, select, [contenteditable="true"], [contenteditable=""]';
    function available(field) {
        return field.matches(editable) && field.getClientRects().length > 0 &&
            getComputedStyle(field).visibility === 'visible' &&
            !field.closest('[inert], [aria-disabled="true"], [aria-hidden="true"]') &&
            !field.matches(':disabled, [readonly], [aria-readonly="true"]') &&
            !/password|one-time-code|cc-/i.test(field.autocomplete || '') &&
            (!(field instanceof HTMLInputElement) ||
                /^(text|search|email|tel|url|number|date|month|week|time|datetime-local|checkbox|radio)$/.test(field.type));
    }
    function path(field) {
        const parts = [];
        for (let node = field; node; node = node.parentElement) {
            if (node.id) {
                const id = '#' + CSS.escape(node.id);
                if (document.querySelectorAll(id).length === 1) {
                    parts.unshift(id);
                    break;
                }
            }
            const index = Array.prototype.indexOf.call(node.parentNode.children, node);
            parts.unshift(node.localName + ':nth-child(' + (index + 1) + ')');
        }
        return parts.join(' > ');
    }
    if (selector === null) {
        const fields = [];
        for (const field of document.querySelectorAll(editable)) {
            if (!available(field)) continue;
            const label = field.labels?.[0]?.cloneNode(true);
            label?.querySelectorAll('input, textarea, select').forEach(node => node.remove());
            const item = {
                selector: path(field),
                label: (field.getAttribute('aria-label') || label?.textContent ||
                    field.placeholder || field.name || field.id || '').trim().slice(0, 120),
                type: field.type || 'editable',
                required: !!field.required
            };
            if (field.options) {
                item.options = Array.from(field.options).filter(o => !o.matches(':disabled'))
                    .slice(0, 30).map(o => o.label.slice(0, 80));
            }
            fields.push(item);
            if (fields.length >= 50) break;
        }
        return JSON.stringify(fields);
    }
    const matches = document.querySelectorAll(selector);
    let field = matches[0];
    // X sometimes puts the test ID on a wrapper around the actual editor.
    if (matches.length === 1 && field.matches('[data-testid^="tweetTextarea_"]') &&
        !field.matches(editable)) {
        const editors = Array.from(field.querySelectorAll(editable)).filter(available);
        if (editors.length === 1) field = editors[0];
    }
    if (matches.length !== 1 || !available(field))
        return 'Choose one visible editable field using browser.fields.';
    const toggle = field.type === 'checkbox' || field.type === 'radio';
    let expected = text;
    if (toggle) {
        if (text !== 'true' && (text !== 'false' || field.type === 'radio'))
            return 'Use true for radio buttons and true or false for checkboxes.';
        expected = text === 'true';
    } else if (field instanceof HTMLSelectElement) {
        const options = Array.from(field.options).filter(o =>
            !o.matches(':disabled') && (o.label.trim() === text || o.value === text));
        if (options.length !== 1 || field.multiple) return 'Choose a unique single-select option.';
        expected = options[0].value;
    }
    if (!verify) {
        field.focus();
        if (toggle) {
            if (field.checked !== expected) field.click();
        } else if (field.isContentEditable) {
            if (document.activeElement !== field) return 'Could not focus the editor.';
            getSelection().selectAllChildren(field);
            // Draft.js handles paste through its own state and cancels the default insertion.
            const data = new DataTransfer();
            data.setData('text/plain', text);
            const paste = new ClipboardEvent('paste', {
                clipboardData: data, bubbles: true, cancelable: true
            });
            if (field.dispatchEvent(paste) && document.activeElement === field &&
                getSelection().rangeCount && field.contains(getSelection().anchorNode) &&
                field.contains(getSelection().focusNode)) {
                document.execCommand('insertText', false, text);
            }
        } else {
            const prototype = field instanceof HTMLSelectElement ? HTMLSelectElement.prototype :
                field instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            Object.getOwnPropertyDescriptor(prototype, 'value').set.call(field, expected);
            field.dispatchEvent(new Event('input', { bubbles: true }));
            field.dispatchEvent(new Event('change', { bubbles: true }));
        }
        if (!field.isContentEditable) field.blur();
        return 'verify';
    }
    const blocks = field.isContentEditable ? field.querySelectorAll('[data-block="true"]') : [];
    const actual = blocks.length ? Array.from(blocks, block => block.textContent).join('\n') :
        toggle ? field.checked : field.isContentEditable ? field.innerText : field.value;
    return actual === expected && field.validity?.valid !== false &&
        field.getAttribute('aria-invalid') !== 'true' ? 'ok' : 'Value changed or failed validation.';
}
