export class IntoUnderlyingByteSource {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        IntoUnderlyingByteSourceFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_intounderlyingbytesource_free(ptr, 0);
    }
    /**
     * @returns {number}
     */
    get autoAllocateChunkSize() {
        const ret = wasm.intounderlyingbytesource_autoAllocateChunkSize(this.__wbg_ptr);
        return ret >>> 0;
    }
    cancel() {
        const ptr = this.__destroy_into_raw();
        wasm.intounderlyingbytesource_cancel(ptr);
    }
    /**
     * @param {ReadableByteStreamController} controller
     * @returns {Promise<any>}
     */
    pull(controller) {
        const ret = wasm.intounderlyingbytesource_pull(this.__wbg_ptr, controller);
        return ret;
    }
    /**
     * @param {ReadableByteStreamController} controller
     */
    start(controller) {
        wasm.intounderlyingbytesource_start(this.__wbg_ptr, controller);
    }
    /**
     * @returns {ReadableStreamType}
     */
    get type() {
        const ret = wasm.intounderlyingbytesource_type(this.__wbg_ptr);
        return __wbindgen_enum_ReadableStreamType[ret];
    }
}
if (Symbol.dispose) IntoUnderlyingByteSource.prototype[Symbol.dispose] = IntoUnderlyingByteSource.prototype.free;

export class IntoUnderlyingSink {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        IntoUnderlyingSinkFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_intounderlyingsink_free(ptr, 0);
    }
    /**
     * @param {any} reason
     * @returns {Promise<any>}
     */
    abort(reason) {
        const ptr = this.__destroy_into_raw();
        const ret = wasm.intounderlyingsink_abort(ptr, reason);
        return ret;
    }
    /**
     * @returns {Promise<any>}
     */
    close() {
        const ptr = this.__destroy_into_raw();
        const ret = wasm.intounderlyingsink_close(ptr);
        return ret;
    }
    /**
     * @param {any} chunk
     * @returns {Promise<any>}
     */
    write(chunk) {
        const ret = wasm.intounderlyingsink_write(this.__wbg_ptr, chunk);
        return ret;
    }
}
if (Symbol.dispose) IntoUnderlyingSink.prototype[Symbol.dispose] = IntoUnderlyingSink.prototype.free;

export class IntoUnderlyingSource {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        IntoUnderlyingSourceFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_intounderlyingsource_free(ptr, 0);
    }
    cancel() {
        const ptr = this.__destroy_into_raw();
        wasm.intounderlyingsource_cancel(ptr);
    }
    /**
     * @param {ReadableStreamDefaultController} controller
     * @returns {Promise<any>}
     */
    pull(controller) {
        const ret = wasm.intounderlyingsource_pull(this.__wbg_ptr, controller);
        return ret;
    }
}
if (Symbol.dispose) IntoUnderlyingSource.prototype[Symbol.dispose] = IntoUnderlyingSource.prototype.free;

/**
 * Apply formatting to the run at the current cursor position or to the selection range.
 *
 * Takes a JSON string with formatting properties:
 * `{"bold": true, "italic": false, "underline": "single",
 *   "strikethrough": false, "fontSize": 24, "fontName": "Arial",
 *   "textColor": "FF0000", "highlight": "FFFF00"}`
 *
 * When there is an active selection (anchor != cursor), formatting is applied to all runs
 * and paragraphs in the selection range. Otherwise, formatting is applied to the run and
 * paragraph at the cursor position.
 *
 * Only properties present in the JSON are changed; omitted properties
 * are left as-is. Returns the updated layout JSON.
 * @param {number} doc_handle
 * @param {string} format_json
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function apply_formatting(doc_handle, format_json, page_size, orientation, margin_pt) {
    let deferred7_0;
    let deferred7_1;
    try {
        const val4 = +doc_handle;
        const val5 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(format_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.apply_formatting(val4, ptr0, len0, ptr1, len1, ptr2, len2, val5);
        var ptr6 = ret[0];
        var len6 = ret[1];
        if (ret[3]) {
            ptr6 = 0; len6 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred7_0 = ptr6;
        deferred7_1 = len6;
        return getStringFromWasm0(ptr6, len6);
    } finally {
        wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
    }
}

/**
 * The dialog's OK: write the spec (see [`ListSpec`]) onto the selection's paragraphs and
 * their list definition. One undo step, one layout — the canonical mutate shape.
 * @param {number} doc_handle
 * @param {string} json
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function apply_list_settings(doc_handle, json, page_size, orientation, margin_pt) {
    let deferred7_0;
    let deferred7_1;
    try {
        const val4 = +doc_handle;
        const val5 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.apply_list_settings(val4, ptr0, len0, ptr1, len1, ptr2, len2, val5);
        var ptr6 = ret[0];
        var len6 = ret[1];
        if (ret[3]) {
            ptr6 = 0; len6 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred7_0 = ptr6;
        deferred7_1 = len6;
        return getStringFromWasm0(ptr6, len6);
    } finally {
        wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
    }
}

/**
 * Apply a [`ModelOp`] (JSON) to the model identified by `handle`.
 *
 * Deserializes the JSON string into a [`wo_common::op::ModelOp`],
 * applies it via [`EditableModel::apply`](wo_common::op::EditableModel::apply),
 * and stores the result back.
 *
 * For DOCX models, uses the extract_body/store_body pattern (§4).
 * @param {number} handle
 * @param {string} op_json
 */
export function apply_op(handle, op_json) {
    const val2 = +handle;
    const ptr0 = passStringToWasm0(op_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.apply_op(val2, ptr0, len0);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * [`apply_op`] with the remote-op caret rule (#coa-same-position-diverges): the DOCX
 * caret moves with the applied text — an insert before it pushes it right, a delete
 * subtracts the characters it covered — so the next local keystroke still ships a path
 * naming the same logical spot. The `==` case is the merge comparator's call
 * (`caret_after_remote`: the local user's next op merges after the applied op). The
 * plain [`apply_op`] keeps the neutral rule (no shift on `==`) — every non-coedit
 * caller and every existing test is unaffected.
 * @param {number} handle
 * @param {string} op_json
 * @param {boolean} caret_after_remote
 */
export function apply_op_ordered(handle, op_json, caret_after_remote) {
    const val2 = +handle;
    const val3 = +caret_after_remote;
    const ptr0 = passStringToWasm0(op_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.apply_op_ordered(val2, ptr0, len0, val3);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Create a model from bytes and return a handle.
 * Apply a structure operation (list, table, section break, horizontal rule,
 * page break, indent) at the current cursor paragraph. A selection spreads the
 * list and indent operations over every paragraph it touches, as in Word.
 *
 * op is one of: "bullet-list" | "ordered-list" | "task-list" | "indent" |
 * "outdent" | "insert-table" | "insert-section-break" |
 * "insert-continuous-section-break" | "horizontal-rule" | "page-break"
 * @param {number} doc_handle
 * @param {string} op
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function apply_structure_op(doc_handle, op, page_size, orientation, margin_pt) {
    let deferred7_0;
    let deferred7_1;
    try {
        const val4 = +doc_handle;
        const val5 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(op, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.apply_structure_op(val4, ptr0, len0, ptr1, len1, ptr2, len2, val5);
        var ptr6 = ret[0];
        var len6 = ret[1];
        if (ret[3]) {
            ptr6 = 0; len6 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred7_0 = ptr6;
        deferred7_1 = len6;
        return getStringFromWasm0(ptr6, len6);
    } finally {
        wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
    }
}

/**
 * [`apply_structure_op`] for the ops that take a value: `insert-hyperlink` (the address, or
 * the JSON `{address, anchor, display, tooltip}` link spec), `insert-bookmark` (the name)
 * and `remove-bookmark` (the name). Every other op ignores `value`.
 * @param {number} doc_handle
 * @param {string} op
 * @param {string} value
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function apply_structure_op_with_value(doc_handle, op, value, page_size, orientation, margin_pt) {
    let deferred8_0;
    let deferred8_1;
    try {
        const val5 = +doc_handle;
        const val6 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3;
        try {
            ptr0 = passStringToWasm0(op, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(value, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len3 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 1, 1); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.apply_structure_op_with_value(val5, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, val6);
        var ptr7 = ret[0];
        var len7 = ret[1];
        if (ret[3]) {
            ptr7 = 0; len7 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred8_0 = ptr7;
        deferred8_1 = len7;
        return getStringFromWasm0(ptr7, len7);
    } finally {
        wasm.__wbindgen_free(deferred8_0, deferred8_1, 1);
    }
}

/**
 * OO `asc_SetUserColor` — presence color for foreign carets/chips.
 * @param {string} color
 */
export function asc_SetUserColor(color) {
    const ptr0 = passStringToWasm0(color, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_SetUserColor(ptr0, len0);
}

/**
 * OO `asc_SetUserId` / `asc_putUserId` (two SDK spellings of the same
 * setter — both aliases land here).
 * @param {string} user_id
 */
export function asc_SetUserId(user_id) {
    const ptr0 = passStringToWasm0(user_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_SetUserId(ptr0, len0);
}

/**
 * OO `asc_SetUserName` / `asc_putUserName`.
 * @param {string} user_name
 */
export function asc_SetUserName(user_name) {
    const ptr0 = passStringToWasm0(user_name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_SetUserName(ptr0, len0);
}

/**
 * OO `asc_addRole(sRoleName, sColor)`: create a fill role for the
 * document. An empty `color` picks the next palette entry
 * ([`ROLE_COLORS`]); the id is engine-generated and the role starts
 * unassigned (`user: ""`). Duplicate names are rejected — the roles
 * editor addresses roles by name. Returns the canonical stored JSON.
 * @param {number} doc_handle
 * @param {string} name
 * @param {string} color
 * @returns {string}
 */
export function asc_addRole(doc_handle, name, color) {
    let deferred5_0;
    let deferred5_1;
    try {
        const val3 = +doc_handle;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(color, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.asc_addRole(val3, ptr0, len0, ptr1, len1);
        var ptr4 = ret[0];
        var len4 = ret[1];
        if (ret[3]) {
            ptr4 = 0; len4 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred5_0 = ptr4;
        deferred5_1 = len4;
        return getStringFromWasm0(ptr4, len4);
    } finally {
        wasm.__wbindgen_free(deferred5_0, deferred5_1, 1);
    }
}

/**
 * OO `asc_canFillRole(oRole)`: may `user_id` fill the fields of `role_id`?
 * False (not an error) for unknown roles — a missing role is simply not
 * fillable. Gates: the protection mode must permit form filling
 * ([`form_filling_allowed`]) and an assigned role only fills for its
 * assignee; unassigned (open) roles fill for anyone.
 * @param {number} doc_handle
 * @param {string} role_id
 * @param {string} user_id
 * @returns {boolean}
 */
export function asc_canFillRole(doc_handle, role_id, user_id) {
    const val3 = +doc_handle;
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(role_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(user_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.asc_canFillRole(val3, ptr0, len0, ptr1, len1);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0] !== 0;
}

/**
 * OO `asc_coAuthoringDisconnect` (ORM-01 row 12): the app drops the
 * co-editing session. Marks the session disconnected and pushes the
 * `WsEvent::CoAuthoringDisconnect` frame the UI banner listens for —
 * the lifecycle-aware sibling of `events::coAuthoringDisconnect`.
 * @param {string} reason
 */
export function asc_coAuthoringDisconnect(reason) {
    const ptr0 = passStringToWasm0(reason, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_coAuthoringDisconnect(ptr0, len0);
}

/**
 * OO `asc_editRole(oRole, sName, sColor)`, WO flavor: patch one role by
 * id with a partial JSON blob `{"name"?, "color"?, "user"?}` (camelCase;
 * missing fields stay, `user: ""` unassigns, an empty patched color
 * falls back to the palette). Positional OO args cannot express a
 * partial patch, so — like the other store-backed setters in this file —
 * the payload rides JSON. Returns the canonical stored JSON.
 * @param {number} doc_handle
 * @param {string} role_id
 * @param {string} json
 * @returns {string}
 */
export function asc_editRole(doc_handle, role_id, json) {
    let deferred5_0;
    let deferred5_1;
    try {
        const val3 = +doc_handle;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(role_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.asc_editRole(val3, ptr0, len0, ptr1, len1);
        var ptr4 = ret[0];
        var len4 = ret[1];
        if (ret[3]) {
            ptr4 = 0; len4 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred5_0 = ptr4;
        deferred5_1 = len4;
        return getStringFromWasm0(ptr4, len4);
    } finally {
        wasm.__wbindgen_free(deferred5_0, deferred5_1, 1);
    }
}

/**
 * Record one form-field fill — the write path behind
 * [`asc_get_filling_status`]. The first call for a `field_id` registers
 * it (with its `required` flag and `role_id`); later calls update the
 * value, the flag (last write wins), and the role. An empty `value`
 * clears the field's content while keeping the registration — that is
 * how a required field re-opens a completed form. Enforces the
 * [`asc_can_fill_role`] gates (unknown role / restricted document / role
 * assigned to someone else are errors, not silent accepts). Returns the
 * canonical stored blob.
 * @param {number} doc_handle
 * @param {string} field_id
 * @param {string} role_id
 * @param {string} value
 * @param {boolean} required
 * @param {string} user_id
 * @returns {string}
 */
export function asc_fillField(doc_handle, field_id, role_id, value, required, user_id) {
    let deferred8_0;
    let deferred8_1;
    try {
        const val5 = +doc_handle;
        const val6 = +required;
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3;
        try {
            ptr0 = passStringToWasm0(field_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(role_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(value, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = passStringToWasm0(user_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len3 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 1, 1); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.asc_fillField(val5, ptr0, len0, ptr1, len1, ptr2, len2, val6, ptr3, len3);
        var ptr7 = ret[0];
        var len7 = ret[1];
        if (ret[3]) {
            ptr7 = 0; len7 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred8_0 = ptr7;
        deferred8_1 = len7;
        return getStringFromWasm0(ptr7, len7);
    } finally {
        wasm.__wbindgen_free(deferred8_0, deferred8_1, 1);
    }
}

/**
 * OO `asc_getAllRoles()`: every role of the document, insertion order.
 * Empty array `[]` when none — the OO default state, not an error.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getAllRoles(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getAllRoles(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getCategory`.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getCategory(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getCategory(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getCreated` (docProps `dcterms:created`).
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getCreated(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getCreated(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getCreator` (docProps `dc:creator`).
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getCreator(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getCreator(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getDescription`.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getDescription(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getDescription(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Document-info blob for a parsed document (camelCase `WasmDocInfo`
 * schema; `null` fields for core properties the part does not carry).
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getDocInfo(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getDocInfo(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getFillingStatus()`: how complete the form is — the
 * [`OFormFillingStatus`] blob computed from the recorded field fills and
 * the current role list (see the struct docs for the `status` states).
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getFillingStatus(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getFillingStatus(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getKeywords`.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getKeywords(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getKeywords(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getLanguage`.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getLanguage(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getLanguage(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getLastModifiedBy` (docProps `cp:lastModifiedBy`).
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getLastModifiedBy(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getLastModifiedBy(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getModified` (docProps `dcterms:modified`).
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getModified(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getModified(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getSigners()`: the stored signer list, `[]` when none was set.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getSigners(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getSigners(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getSubject`.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getSubject(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getSubject(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getTitle`.
 * @param {number} doc_handle
 * @returns {string}
 */
export function asc_getTitle(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.asc_getTitle(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * OO `asc_getUserId` — the current user id (`""` before any setter ran).
 * @returns {string}
 */
export function asc_getUserId() {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.asc_getUserId();
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

/**
 * OO `asc_getUserName` — the current display name (`""` before any
 * setter ran; OO returns `''` in the same situation).
 * @returns {string}
 */
export function asc_getUserName() {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.asc_getUserName();
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

/**
 * OO `asc_isSupportFeature` — feature detection for the UI shell.
 * @param {string} feature
 * @returns {boolean}
 */
export function asc_isSupportFeature(feature) {
    const ptr0 = passStringToWasm0(feature, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.asc_isSupportFeature(ptr0, len0);
    return ret !== 0;
}

/**
 * OO `asc_putUserId` — UI-facing alias of `asc_SetUserId`.
 * @param {string} user_id
 */
export function asc_putUserId(user_id) {
    const ptr0 = passStringToWasm0(user_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_putUserId(ptr0, len0);
}

/**
 * OO `asc_putUserName` — UI-facing alias of `asc_SetUserName`.
 * @param {string} user_name
 */
export function asc_putUserName(user_name) {
    const ptr0 = passStringToWasm0(user_name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_putUserName(ptr0, len0);
}

/**
 * OO `asc_removeRole(oRole)`: drop the role by id. Field fills recorded
 * under the role are kept (document data outlives role bookkeeping; the
 * status breakdown just stops listing the role). Returns the removed
 * role's canonical JSON so the UI can offer an undo.
 * @param {number} doc_handle
 * @param {string} role_id
 * @returns {string}
 */
export function asc_removeRole(doc_handle, role_id) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(role_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.asc_removeRole(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * OO `asc_setDocId` — the collaboration server's document id.
 * @param {string} doc_id
 */
export function asc_setDocId(doc_id) {
    const ptr0 = passStringToWasm0(doc_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_setDocId(ptr0, len0);
}

/**
 * OO `asc_setServerVersion` — the collaboration server's build/version.
 * @param {string} version
 */
export function asc_setServerVersion(version) {
    const ptr0 = passStringToWasm0(version, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_setServerVersion(ptr0, len0);
}

/**
 * OO `asc_setSigners(aSigners)`: replace the document's signer list — a
 * camelCase `[{id, name, date, image}]` array ([`AscSigner`]). Ids must
 * be non-empty and unique; `date`/`image` default to `""`. Returns the
 * canonical stored JSON.
 * @param {number} doc_handle
 * @param {string} json
 * @returns {string}
 */
export function asc_setSigners(doc_handle, json) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.asc_setSigners(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * OO `asc_setToken` — the collaboration JWT.
 * @param {string} token
 */
export function asc_setToken(token) {
    const ptr0 = passStringToWasm0(token, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_setToken(ptr0, len0);
}

/**
 * OO `asc_setUrlChanges` — the changes-stream URL for co-editing.
 * @param {string} url
 */
export function asc_setUrlChanges(url) {
    const ptr0 = passStringToWasm0(url, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.asc_setUrlChanges(ptr0, len0);
}

/**
 * Clear a canvas to transparent.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 *
 * # Returns
 * * `Result<(), String>` - Ok(()) on success, error message on failure
 * @param {number} handle
 */
export function clear_canvas(handle) {
    const ret = wasm.clear_canvas(handle);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Remove the installed sink; frames are dropped (never queued) until a new
 * sink is set — the UI re-pulls state through the pull exports.
 */
export function clear_event_sink() {
    wasm.clear_event_sink();
}

/**
 * OO `coAuthoringDisconnect()` object-op (ORM-01 row 12): the app asks the
 * engine to drop the co-editing session; the engine answers by pushing the
 * `WsEvent::CoAuthoringDisconnect` frame the UI banner listens for.
 * @param {string} reason
 */
export function coAuthoringDisconnect(reason) {
    const ptr0 = passStringToWasm0(reason, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    wasm.coAuthoringDisconnect(ptr0, len0);
}

/**
 * Collapse the active selection to its head (the caret stays where it is, the anchor is
 * dropped) — the find dialog's Escape. VISUAL ONLY: no text is deleted. It lives here, not
 * in lib.rs, because the crate-internal `collapse_selection(doc_handle, &mut body)` of the
 * EDIT path already owns that name there (it deletes the selected range).
 * @param {number} doc_handle
 */
export function collapse_selection(doc_handle) {
    wasm.collapse_selection(doc_handle);
}

/**
 * Create a new offscreen canvas with the given dimensions.
 *
 * # Arguments
 * * `width` - Canvas width in pixels
 * * `height` - Canvas height in pixels
 *
 * # Returns
 * * `u32` - Unique handle for the canvas instance
 *
 * # Example
 * ```javascript
 * const handle = create_canvas(800, 600);
 * // Use handle for subsequent operations
 * ```
 * @param {number} width
 * @param {number} height
 * @returns {number}
 */
export function create_canvas(width, height) {
    const ret = wasm.create_canvas(width, height);
    return ret >>> 0;
}

/**
 * Create a document from DOCX bytes and return a handle.
 *
 * The document is parsed using wo-ooxml's OoxmlParser and stored
 * in a global store. Returns a handle that can be used with
 * `layout_document_pages()` and `render_page_to_canvas()`.
 * @param {Uint8Array | number[]} doc_bytes
 * @param {string} format
 * @returns {number}
 */
export function create_document(doc_bytes, format) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passArray8ToWasm0(doc_bytes, wasm.__wbindgen_malloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(format, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.create_document(ptr0, len0, ptr1, len1);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0] >>> 0;
}

/**
 *
 * For the stub model (`fmt = "stub"`), `bytes` must be a JSON array
 * of paragraph strings: `"[\"Hello\", \"World\"]"`.
 *
 * Future engines will accept their own formats ("docx", "xlsx", …).
 * @param {Uint8Array | number[]} bytes
 * @param {string} fmt
 * @returns {number}
 */
export function create_model(bytes, fmt) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(fmt, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.create_model(ptr0, len0, ptr1, len1);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0] >>> 0;
}

/**
 * Delete the active selection and re-layout.
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function delete_selection(doc_handle, page_size, orientation, margin_pt) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val3 = +doc_handle;
        const val4 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.delete_selection(val3, ptr0, len0, ptr1, len1, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * The document's model (`DocxBody`) as JSON — the gates' model truth for comments, revisions,
 * fields, headers, footnotes … without one probe per feature (`window.woProbe("model")`).
 * @param {number} doc_handle
 * @returns {string}
 */
export function dump_model(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.dump_model(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Long-tail passthrough (P3-E01): push any unnamed OO callback through the
 * `WsEvent::Other { name, data }` fallback 1:1 — `name` is the OO callback
 * name and `data_json` its payload verbatim. Non-JSON input degrades to
 * `null` (never an error). Returns whether a sink consumed the frame (same
 * contract as `emit_event`).
 * @param {string} name
 * @param {string} data_json
 * @returns {boolean}
 */
export function emitOtherEvent(name, data_json) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(data_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.emitOtherEvent(ptr0, len0, ptr1, len1);
    return ret !== 0;
}

/**
 * Flush canvas pixel data to a Web Canvas element.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 * * `canvas_id` - ID of the HTML canvas element to render to
 *
 * # Returns
 * * `Result<(), String>` - Ok(()) on success, error message on failure
 *
 * # Example
 * ```javascript
 * flush_to_canvas(handle, "myCanvas");
 * ```
 * @param {number} handle
 * @param {string} canvas_id
 */
export function flush_to_canvas(handle, canvas_id) {
    const val2 = +handle;
    const ptr0 = passStringToWasm0(canvas_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.flush_to_canvas(val2, ptr0, len0);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Read back the `cc-role` blob for one content control (`"null"` when
 * nothing was stored — same convention as props' store-backed kinds).
 * @param {number} doc_handle
 * @param {string} cc_id
 * @returns {string}
 */
export function getCcRole(doc_handle, cc_id) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(cc_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.getCcRole(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * Pull getter for the session doc id (`None`/`null` until set).
 * @returns {string | undefined}
 */
export function getDocId() {
    const ret = wasm.getDocId();
    let v1;
    if (ret[0] !== 0) {
        v1 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v1;
}

/**
 * Read back the protection blob for a handle. Returns the unprotected
 * default (`{"mode":"none","allowPrint":true,"allowCopy":true}`) when
 * nothing was set — the OO unprotected state, not an error.
 * @param {number} doc_handle
 * @returns {string}
 */
export function getDocumentRestriction(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.getDocumentRestriction(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Pull getter for the server version.
 * @returns {string | undefined}
 */
export function getServerVersion() {
    const ret = wasm.getServerVersion();
    let v1;
    if (ret[0] !== 0) {
        v1 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v1;
}

/**
 * Pull getter for the session token.
 * @returns {string | undefined}
 */
export function getToken() {
    const ret = wasm.getToken();
    let v1;
    if (ret[0] !== 0) {
        v1 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v1;
}

/**
 * Pull getter for the changes URL.
 * @returns {string | undefined}
 */
export function getUrlChanges() {
    const ret = wasm.getUrlChanges();
    let v1;
    if (ret[0] !== 0) {
        v1 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v1;
}

/**
 * Read back the identity blob (canonical `WasmUserInfo` JSON).
 * @returns {string}
 */
export function getUserInfo() {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.getUserInfo();
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Read back the version-history blob (empty `entries` when nothing was
 * set).
 * @param {number} doc_handle
 * @returns {string}
 */
export function getVersionHistory(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.getVersionHistory(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * The document's bookmarks as JSON — one object per catalogue entry in catalogue order:
 * `{"id":"1","name":"bm1","para":0,"offset":4,"hidden":false}`. `para`/`offset` place the
 * bookmark's START marker in the caret's unit (flat paragraph index + char offset — where
 * "Go to" lands and the key the dialog's position sort orders by); `hidden` is Word's rule —
 * names starting with `_` (`_Toc…`, `_GoBack`) are the machinery's own bookmarks, which the
 * Bookmarks dialog hides until "Hidden bookmarks" is ticked.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_bookmarks(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_bookmarks(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Get canvas dimensions.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 *
 * # Returns
 * * `String` - JSON string with width and height
 * @param {number} handle
 * @returns {string}
 */
export function get_canvas_size(handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_canvas_size(handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * The caret paragraph's list level, 1-based like the ribbon's gallery (`ilvl` + 1) — for a
 * status that names the level a Promote / Demote actually reached.
 * @param {number} doc_handle
 * @returns {number}
 */
export function get_caret_list_level(doc_handle) {
    const ret = wasm.get_caret_list_level(doc_handle);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0];
}

/**
 * The document's column setup (DD-COLUMNS) as JSON `{num, space, sep, width}`, twips —
 * what its own `sectPr` carries (Word's one-column defaults when absent). The Columns
 * dialog's prefill: a re-opened file reports the columns it persists.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_columns(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_columns(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Get the current cursor position as JSON.
 *
 * Returns `{para, line, charIdx, x, y}` or null if no cursor is set.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_cursor_position(doc_handle) {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.get_cursor_position(doc_handle);
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

/**
 * The current paragraph's list state as JSON — the dialog's prefill. The level values
 * come from the document's own definition when it has one, from the renderer's legacy
 * synthesis table for a fresh `apply_structure_op` list, and are nulls for a plain
 * paragraph.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_list_settings(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_list_settings(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * The handle's page geometry as JSON (`{w,h,t,b,l,r,gutter,paperSrc,orient}`, points) —
 * the applied record when one exists, else what the document's own `sectPr` carries (a
 * re-opened file reports its persisted page setup). `gutter`/`paperSrc` always read the
 * sectPr (the record does not carry them; the persist does). An error names the absence
 * honestly.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_page_geometry(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_page_geometry(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Get the raw RGBA pixel data from a canvas.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 *
 * # Returns
 * * `Vec<u8>` - RGBA pixel data (4 bytes per pixel, row-major order)
 *
 * # Example
 * ```javascript
 * const pixels = get_pixel_data(handle);
 * // pixels[0] = R, pixels[1] = G, pixels[2] = B, pixels[3] = A
 * ```
 * @param {number} handle
 * @returns {Uint8Array}
 */
export function get_pixel_data(handle) {
    const ret = wasm.get_pixel_data(handle);
    if (ret[3]) {
        throw takeFromExternrefTable0(ret[2]);
    }
    var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
    wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    return v1;
}

/**
 * Get the current property blob for a kind at the document cursor.
 *
 * Model-backed kinds read the model at the cursor and return `{}` when
 * the body is empty or the cursor is not on a paragraph (same convention
 * as `get_run_formatting`). Store-backed kinds return the stored blob or
 * `"null"` when nothing was stored yet.
 * @param {number} doc_handle
 * @param {string} kind
 * @returns {string}
 */
export function get_property(doc_handle, kind) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(kind, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.get_property(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * Selection-like highlight rectangles for an EXPLICIT range (a match), as per-page JSON
 * arrays of `{x,y,w,h}` — same shape as [`get_selection_rects`]. The find dialog draws them.
 * @param {number} doc_handle
 * @param {number} para
 * @param {number} start
 * @param {number} end
 * @returns {string}
 */
export function get_range_rects(doc_handle, para, start, end) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_range_rects(doc_handle, para, start, end);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Get the formatting of the run at the current cursor position.
 *
 * Returns JSON: `{"bold": true, "italic": false, ...}`
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_run_formatting(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_run_formatting(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * The image at the caret as a data URL (the ocr plugin's input). The caret's block when it
 * IS a picture, else the block right after it — where the `insert-image` op lands a picture
 * (an image block has no text, so the caret of a click "next to the picture" sits on the
 * neighbouring paragraph, and that pairing is the selection the plugin means).
 * `Err` names why there is no picture to read.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_selected_image(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_selected_image(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Selected text (paragraphs joined with \n). Empty when nothing is selected.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_selected_text(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_selected_text(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * The hyperlink under the current selection — the Link dialog's read side (prefill and
 * edit mode). One JSON object: `{"kind":"external"|"anchor"|"none", "address"?, "anchor"?,
 * "display"?, "tooltip"?}`. The linked range's runs carry the model's fields; `display` is
 * the linked text (OO's "Selected text fragment").
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_selection_link(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_selection_link(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Get the current selection highlight rectangles as JSON.
 *
 * Returns a per-page array of `[{x,y,w,h}, ...]` in canvas pixel space
 * (empty per-page arrays when nothing is selected). The frontend calls this
 * after drag/selection changes to draw highlights without a full re-layout.
 * @param {number} doc_handle
 * @returns {string}
 */
export function get_selection_rects(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.get_selection_rects(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Put the selection ON the bookmark named `name` — anchor at its start marker, caret at its
 * end marker (the whole range selected, [`select_range`]'s shape; a point bookmark collapses
 * the caret onto the marker) — and re-layout: the Bookmarks dialog's "Go to". The layout is
 * the same call the find dialog's Next/Previous jump scrolls from.
 * @param {number} doc_handle
 * @param {string} name
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function goto_bookmark(doc_handle, name, page_size, orientation, margin_pt) {
    let deferred7_0;
    let deferred7_1;
    try {
        const val4 = +doc_handle;
        const val5 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.goto_bookmark(val4, ptr0, len0, ptr1, len1, ptr2, len2, val5);
        var ptr6 = ret[0];
        var len6 = ret[1];
        if (ret[3]) {
            ptr6 = 0; len6 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred7_0 = ptr6;
        deferred7_1 = len6;
        return getStringFromWasm0(ptr6, len6);
    } finally {
        wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
    }
}

/**
 * Insert a character at the current cursor position, re-layout, and re-render.
 *
 * Returns the updated layout JSON (same format as `layout_document`).
 * The cursor advances past the inserted character.
 * @param {number} doc_handle
 * @param {string} key
 * @param {boolean} _ctrl
 * @param {boolean} _shift
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function handle_key_event(doc_handle, key, _ctrl, _shift, page_size, orientation, margin_pt) {
    let deferred9_0;
    let deferred9_1;
    try {
        const val4 = +doc_handle;
        const val5 = +_ctrl;
        const val6 = +_shift;
        const val7 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(key, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.handle_key_event(val4, ptr0, len0, val5, val6, ptr1, len1, ptr2, len2, val7);
        var ptr8 = ret[0];
        var len8 = ret[1];
        if (ret[3]) {
            ptr8 = 0; len8 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred9_0 = ptr8;
        deferred9_1 = len8;
        return getStringFromWasm0(ptr8, len8);
    } finally {
        wasm.__wbindgen_free(deferred9_0, deferred9_1, 1);
    }
}

/**
 * Mouse move while dragging: move the cursor but keep the selection anchor.
 * @param {number} doc_handle
 * @param {number} page_index
 * @param {number} x
 * @param {number} y
 * @returns {string}
 */
export function handle_mouse_drag(doc_handle, page_index, x, y) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.handle_mouse_drag(doc_handle, page_index, x, y);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Mouse click: move the cursor and collapse the selection onto it.
 *
 * Returns JSON: `{para, line, char_idx, x, y, found}` or error string.
 * @param {number} doc_handle
 * @param {number} page_index
 * @param {number} x
 * @param {number} y
 * @returns {string}
 */
export function handle_mouse_event(doc_handle, page_index, x, y) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.handle_mouse_event(doc_handle, page_index, x, y);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Initialize the WASM module.
 *
 * Sets up panic hook for better error messages in the browser.
 * Call this before using any other functions.
 *
 * # Example
 * ```javascript
 * init();
 * const handle = create_canvas(800, 600);
 * ```
 */
export function init() {
    wasm.init();
}

/**
 * Insert a whole string at the cursor (clipboard paste), one relayout at the end.
 * @param {number} doc_handle
 * @param {string} text
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function insert_text(doc_handle, text, page_size, orientation, margin_pt) {
    let deferred7_0;
    let deferred7_1;
    try {
        const val4 = +doc_handle;
        const val5 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(text, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.insert_text(val4, ptr0, len0, ptr1, len1, ptr2, len2, val5);
        var ptr6 = ret[0];
        var len6 = ret[1];
        if (ret[3]) {
            ptr6 = 0; len6 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred7_0 = ptr6;
        deferred7_1 = len6;
        return getStringFromWasm0(ptr6, len6);
    } finally {
        wasm.__wbindgen_free(deferred7_0, deferred7_1, 1);
    }
}

/**
 * Layout the model and optionally render to a canvas.
 *
 * `opts_json` — layout options (see [`StubLayoutOpts`](stub_model::StubLayoutOpts)):
 * ```json
 * { "width": 794, "height": 1123, "fontSize": 12, "marginPt": 72 }
 * ```
 *
 * `canvas` — canvas handle (0 = layout only, no rendering).
 *
 * Returns layout JSON:
 * ```json
 * { "pages": [{ "width": 794, "height": 1123, "paragraphs": [...] }] }
 * ```
 * @param {number} handle
 * @param {string} opts_json
 * @param {number} canvas
 * @returns {string}
 */
export function layout_and_render(handle, opts_json, canvas) {
    let deferred5_0;
    let deferred5_1;
    try {
        const val2 = +handle;
        const val3 = +canvas;
        const ptr0 = passStringToWasm0(opts_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.layout_and_render(val2, ptr0, len0, val3);
        var ptr4 = ret[0];
        var len4 = ret[1];
        if (ret[3]) {
            ptr4 = 0; len4 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred5_0 = ptr4;
        deferred5_1 = len4;
        return getStringFromWasm0(ptr4, len4);
    } finally {
        wasm.__wbindgen_free(deferred5_0, deferred5_1, 1);
    }
}

/**
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function layout_document(doc_handle, page_size, orientation, margin_pt) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val3 = +doc_handle;
        const val4 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.layout_document(val3, ptr0, len0, ptr1, len1, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * Set the capture window's paused flag: `true` drops every step fed until
 * the flag goes back to `false`. Err when nothing is recording.
 * @param {boolean} paused
 * @returns {string}
 */
export function macroPauseRecording(paused) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.macroPauseRecording(paused);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Replay the recorded steps against `doc_handle`: every step is
 * re-dispatched through the very same [`crate::apply_structure_op_with_value`]
 * arm it was recorded from (with the current page setup), so the document
 * mutates exactly as it did while the window was open. Returns a JSON
 * summary `{applied, failed, errors, layout}` (`layout` = the last
 * successful op's layout JSON, `""` when nothing applied). Err while a
 * recording is open or when nothing is recorded.
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function macroPlayback(doc_handle, page_size, orientation, margin_pt) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val3 = +doc_handle;
        const val4 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.macroPlayback(val3, ptr0, len0, ptr1, len1, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * Capture one engine op into the open window (the editor's dispatch calls
 * this for every engine op while recording). Err outside a recording; a
 * step fed to a paused window is acknowledged but dropped.
 * @param {string} op
 * @param {string} value
 * @returns {string}
 */
export function macroRecordOp(op, value) {
    let deferred4_0;
    let deferred4_1;
    try {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(op, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(value, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.macroRecordOp(ptr0, len0, ptr1, len1);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * Start a fresh capture window (any previously recorded steps are dropped).
 * Err while a recording is already running — stop it first.
 * @returns {string}
 */
export function macroRecordStart() {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.macroRecordStart();
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Close the capture window. The steps stay and can be replayed.
 * @returns {string}
 */
export function macroRecordStop() {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.macroRecordStop();
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * The recorder's state as JSON: `{recording, paused, steps, runs, ops}`
 * (`ops` = the recorded op names in order).
 * @returns {string}
 */
export function macroStatus() {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.macroStatus();
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

/**
 * Serialize the model back to bytes.
 *
 * For the stub model, returns a JSON array of paragraph strings.
 * For DOCX, serializes using the stored OoxmlDocument via wo-ooxml serializer (§2.3).
 * @param {number} handle
 * @returns {Uint8Array}
 */
export function model_to_bytes(handle) {
    const ret = wasm.model_to_bytes(handle);
    if (ret[3]) {
        throw takeFromExternrefTable0(ret[2]);
    }
    var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
    wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    return v1;
}

/**
 * Redo the last undone edit. Returns layout JSON, or "{}" when nothing to redo.
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function redo(doc_handle, page_size, orientation, margin_pt) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val3 = +doc_handle;
        const val4 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.redo(val3, ptr0, len0, ptr1, len1, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * Re-lay-out the EDITED model (what every op returns) without touching it — for hosts that
 * need the live layout JSON between ops (a ruler, a navigation pane). Unlike `layout_document`
 * this reads the edited body, not the pristine bytes; the selection anchor is left alone.
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function relayout(doc_handle, page_size, orientation, margin_pt) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val3 = +doc_handle;
        const val4 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.relayout(val3, ptr0, len0, ptr1, len1, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * Release a canvas and free its memory.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 *
 * # Returns
 * * `Result<(), String>` - Ok(()) on success, error message on failure
 * @param {number} handle
 */
export function release_canvas(handle) {
    const ret = wasm.release_canvas(handle);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Release a document and all its cached data.
 * @param {number} doc_handle
 */
export function release_document(doc_handle) {
    const ret = wasm.release_document(doc_handle);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Release a PDF model and free its resources.
 * @param {number} handle
 */
export function release_pdf_model(handle) {
    const ret = wasm.release_pdf_model(handle);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Release a stub model and free its resources.
 * @param {number} handle
 */
export function release_stub_model(handle) {
    const ret = wasm.release_stub_model(handle);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Render an image on a canvas.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 * * `image_data` - Image bytes (PNG, JPEG, etc.)
 * * `x` - Destination x coordinate
 * * `y` - Destination y coordinate
 * * `w` - Destination width in pixels
 * * `h` - Destination height in pixels
 *
 * # Returns
 * * `Result<(), String>` - Ok(()) on success, error message on failure
 * @param {number} handle
 * @param {Uint8Array | number[]} image_data
 * @param {number} x
 * @param {number} y
 * @param {number} w
 * @param {number} h
 */
export function render_image(handle, image_data, x, y, w, h) {
    const val2 = +handle;
    const val3 = +x;
    const val4 = +y;
    const val5 = +w;
    const val6 = +h;
    const ptr0 = passArray8ToWasm0(image_data, wasm.__wbindgen_malloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.render_image(val2, ptr0, len0, val3, val4, val5, val6);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Render a laid-out page to a canvas.
 * @param {number} doc_handle
 * @param {number} page_index
 * @param {number} canvas_handle
 */
export function render_laid_out_page(doc_handle, page_index, canvas_handle) {
    const ret = wasm.render_laid_out_page(doc_handle, page_index, canvas_handle);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Render a document page to a canvas.
 *
 * Parses the document bytes, lays out the content, and renders it
 * to an offscreen canvas. Returns the canvas handle for pixel data
 * retrieval or flushing to a visible canvas element.
 *
 * Currently supports DOCX format only. Other formats return an error.
 *
 * # Arguments
 * * `doc_bytes` - Document bytes (e.g., from a DOCX file)
 * * `format` - Document format identifier (only "docx" supported)
 * * `width` - Output width in pixels (optional, defaults to 794 ≈ A4 at 96 DPI)
 * * `height` - Output height in pixels (optional, defaults to 1123 ≈ A4 at 96 DPI)
 *
 * # Returns
 * * `Result<u32, String>` - Canvas handle on success, error message on failure
 *
 * # Example
 * ```javascript
 * const handle = await render_page(docBytes, "docx", 800, 600);
 * if (typeof handle !== 'number') {
 *   console.error(handle); // Error message
 * } else {
 *   const pixels = get_pixel_data(handle);
 * }
 * ```
 * @param {Uint8Array | number[]} doc_bytes
 * @param {string} format
 * @param {number | null} [width]
 * @param {number | null} [height]
 * @returns {number}
 */
export function render_page(doc_bytes, format, width, height) {
    const val3 = +(isLikeNone(width) ? Number.MAX_SAFE_INTEGER : (width) >>> 0);
    const val4 = +(isLikeNone(height) ? Number.MAX_SAFE_INTEGER : (height) >>> 0);
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passArray8ToWasm0(doc_bytes, wasm.__wbindgen_malloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(format, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.render_page(ptr0, len0, ptr1, len1, val3, val4);
    if (ret[2]) {
        throw takeFromExternrefTable0(ret[1]);
    }
    return ret[0] >>> 0;
}

/**
 * Render a rectangle on a canvas.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 * * `x` - Rectangle x coordinate
 * * `y` - Rectangle y coordinate
 * * `w` - Rectangle width
 * * `h` - Rectangle height
 * * `color` - CSS color string (e.g., "#FF0000", "rgb(255,0,0)", "red")
 *
 * # Returns
 * * `Result<(), String>` - Ok(()) on success, error message on failure
 *
 * # Example
 * ```javascript
 * render_rect(handle, 10, 10, 100, 100, "#FF0000");
 * ```
 * @param {number} handle
 * @param {number} x
 * @param {number} y
 * @param {number} w
 * @param {number} h
 * @param {string} color
 */
export function render_rect(handle, x, y, w, h, color) {
    const val2 = +handle;
    const val3 = +x;
    const val4 = +y;
    const val5 = +w;
    const val6 = +h;
    const ptr0 = passStringToWasm0(color, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.render_rect(val2, val3, val4, val5, val6, ptr0, len0);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Render text on a canvas.
 *
 * # Arguments
 * * `handle` - Canvas handle from create_canvas()
 * * `text` - Text string to render
 * * `x` - Text x coordinate
 * * `y` - Text y coordinate (baseline)
 * * `color` - CSS color string (optional, defaults to black)
 * * `size` - Font size in pixels (optional, defaults to 12)
 *
 * # Returns
 * * `Result<(), String>` - Ok(()) on success, error message on failure
 *
 * # Example
 * ```javascript
 * render_text(handle, "Hello, World!", 50, 50, "#000000", 16);
 * ```
 * @param {number} handle
 * @param {string} text
 * @param {number} x
 * @param {number} y
 * @param {string | null} [color]
 * @param {number | null} [size]
 */
export function render_text(handle, text, x, y, color, size) {
    const val3 = +handle;
    const val4 = +x;
    const val5 = +y;
    const val6 = +(isLikeNone(size) ? Number.MAX_SAFE_INTEGER : Math.fround(size));
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(text, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = isLikeNone(color) ? 0 : passStringToWasm0(color, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.render_text(val3, ptr0, len0, val4, val5, ptr1, len1, val6);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Replace matches of `query` with `replacement`.
 *
 * * `all = false` replaces the match that equals the CURRENT selection (anchor..caret); anything
 *   else is the honest Err `"no match selected"`.
 * * `all = true` replaces every match, left-to-right, re-searching after each replacement and
 *   resuming PAST the inserted text (a replacement containing the query cannot loop).
 *
 * One undo step per call. The layout JSON comes back like every mutating call.
 * @param {number} doc_handle
 * @param {string} query
 * @param {string} replacement
 * @param {boolean} case_sensitive
 * @param {boolean} whole_words
 * @param {boolean} all
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function replace_matches(doc_handle, query, replacement, case_sensitive, whole_words, all, page_size, orientation, margin_pt) {
    let deferred11_0;
    let deferred11_1;
    try {
        const val5 = +doc_handle;
        const val6 = +case_sensitive;
        const val7 = +whole_words;
        const val8 = +all;
        const val9 = +margin_pt;
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3;
        try {
            ptr0 = passStringToWasm0(query, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(replacement, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len3 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 1, 1); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.replace_matches(val5, ptr0, len0, ptr1, len1, val6, val7, val8, ptr2, len2, ptr3, len3, val9);
        var ptr10 = ret[0];
        var len10 = ret[1];
        if (ret[3]) {
            ptr10 = 0; len10 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred11_0 = ptr10;
        deferred11_1 = len10;
        return getStringFromWasm0(ptr10, len10);
    } finally {
        wasm.__wbindgen_free(deferred11_0, deferred11_1, 1);
    }
}

/**
 * Reset the session to the pristine state (OO re-`asc_docs_api` on editor
 * re-init): connection fields, identity, and the connected flag.
 */
export function resetSession() {
    wasm.resetSession();
}

/**
 * All non-overlapping matches of `query` as JSON `{"matches":[{"para":p,"start":s,"end":e},…]}`.
 * @param {number} doc_handle
 * @param {string} query
 * @param {boolean} case_sensitive
 * @param {boolean} whole_words
 * @returns {string}
 */
export function search_document(doc_handle, query, case_sensitive, whole_words) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val2 = +doc_handle;
        const val3 = +case_sensitive;
        const val4 = +whole_words;
        const ptr0 = passStringToWasm0(query, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.search_document(val2, ptr0, len0, val3, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * The chart click gesture (X-CHART-WIRE): hit-test the document's charts at the page point
 * (`ops::chart::chart_at` — the layout's own placement rule, so a click can never select a
 * rect the page does not show) and make the hit the ONLY selected chart
 * (`ops::chart::select_chart`); a miss clears the selection, like Word's click on empty
 * canvas. Answers `None` when nothing changed (a miss on an unselected chart — the host
 * keeps its text-caret path and its `chartSelected` context is false); `Some(layout)` when
 * the selection flipped, the layout JSON being the repaint (its per-page `charts` entries
 * carry the new `selected` flags — and the rects the host hit-tests against).
 * @param {number} doc_handle
 * @param {number} x
 * @param {number} y
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string | undefined}
 */
export function select_chart_at(doc_handle, x, y, page_size, orientation, margin_pt) {
    const val3 = +doc_handle;
    const val4 = +x;
    const val5 = +y;
    const val6 = +margin_pt;
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.select_chart_at(val3, val4, val5, ptr0, len0, ptr1, len1, val6);
    if (ret[3]) {
        throw takeFromExternrefTable0(ret[2]);
    }
    let v7;
    if (ret[0] !== 0) {
        v7 = getStringFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    }
    return v7;
}

/**
 * Make `[start, end)` of flat paragraph `para` the real selection (anchor at `start`, caret at
 * `end`) and re-layout — the find dialog's Next/Previous jump.
 * @param {number} doc_handle
 * @param {number} para
 * @param {number} start
 * @param {number} end
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function select_range(doc_handle, para, start, end, page_size, orientation, margin_pt) {
    let deferred9_0;
    let deferred9_1;
    try {
        const val3 = +doc_handle;
        const val4 = +para;
        const val5 = +start;
        const val6 = +end;
        const val7 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.select_range(val3, val4, val5, val6, ptr0, len0, ptr1, len1, val7);
        var ptr8 = ret[0];
        var len8 = ret[1];
        if (ret[3]) {
            ptr8 = 0; len8 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred9_0 = ptr8;
        deferred9_1 = len8;
        return getStringFromWasm0(ptr8, len8);
    } finally {
        wasm.__wbindgen_free(deferred9_0, deferred9_1, 1);
    }
}

/**
 * Double-click: select the word under the pointer — anchor at its first character, caret
 * just after its last, the exact shape `delete_selection`/clipboard/copy expect (same as a
 * drag select, one gesture). Before 2026-12-16 a double-click was just two plain clicks:
 * a collapsed caret, so no more than ONE character could ever be grabbed by double-click.
 * A double-click ON whitespace or punctuation collapses to the caret (a plain click); `_`
 * binds so `user_name` selects whole.
 * @param {number} doc_handle
 * @param {number} page_index
 * @param {number} x
 * @param {number} y
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function select_word(doc_handle, page_index, x, y, page_size, orientation, margin_pt) {
    let deferred9_0;
    let deferred9_1;
    try {
        const val3 = +doc_handle;
        const val4 = +page_index;
        const val5 = +x;
        const val6 = +y;
        const val7 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.select_word(val3, val4, val5, val6, ptr0, len0, ptr1, len1, val7);
        var ptr8 = ret[0];
        var len8 = ret[1];
        if (ret[3]) {
            ptr8 = 0; len8 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred9_0 = ptr8;
        deferred9_1 = len8;
        return getStringFromWasm0(ptr8, len8);
    } finally {
        wasm.__wbindgen_free(deferred9_0, deferred9_1, 1);
    }
}

/**
 * Serialize the document back to DOCX bytes.
 *
 * Returns a `Uint8Array` of the complete DOCX file (ZIP of XML).
 * Call this before saving to get the modified document.
 *
 * When the original file bytes are known (DOC_STORE, populated by
 * create_docx_model), the edited `word/document.xml` is merged into the
 * ORIGINAL package instead of emitting a minimal 6-part one: parts the
 * engine model cannot represent (theme, fonts, media, numbering, settings,
 * customXml, app.xml, thumbnail) survive edit+save cycles.
 * @param {number} doc_handle
 * @returns {Uint8Array}
 */
export function serialize_document(doc_handle) {
    const ret = wasm.serialize_document(doc_handle);
    if (ret[3]) {
        throw takeFromExternrefTable0(ret[2]);
    }
    var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
    wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    return v1;
}

/**
 * Serialize the document back to ODT bytes — the CANONICAL save format.
 *
 * ODT is the standard document format (2026-12-06 directive): the edited
 * `DocxBody` is bridged to an [`wo_odf::OdfDocument`] through this crate's
 * [`odt_bridge::docx_body_to_odf`] (the save half of the ODT bridge) and
 * emitted by wo-odf's [`wo_odf::OdfSerializer`] as a real ODT package
 * (mimetype + content.xml + meta.xml + manifest). [`serialize_document`]
 * (DOCX) stays UNCHANGED as the alternative export.
 * @param {number} doc_handle
 * @returns {Uint8Array}
 */
export function serialize_document_to_odt(doc_handle) {
    const ret = wasm.serialize_document_to_odt(doc_handle);
    if (ret[3]) {
        throw takeFromExternrefTable0(ret[2]);
    }
    var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
    wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
    return v1;
}

/**
 * Pull getter: is the session still connected? (`false` between
 * `asc_coAuthoringDisconnect` and the next `reset_session`.)
 * @returns {boolean}
 */
export function sessionIsConnected() {
    const ret = wasm.sessionIsConnected();
    return ret !== 0;
}

/**
 * Set the `cc-role` kind blob for one content control
 * (`{id, role}`, camelCase — the contract a future
 * `set_property("cc-role", …)` kind shares). Returns the canonical stored
 * JSON; unknown roles are rejected.
 * @param {number} doc_handle
 * @param {string} json
 * @returns {string}
 */
export function setCcRole(doc_handle, json) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.setCcRole(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * Set the document-protection blob for a handle (`asc_setRestriction` /
 * `asc_setEditType` family, ORM-01 protection group). Accepts the
 * camelCase `DocumentRestriction` schema — `mode` one of
 * `none | readOnly | comment-only | fill-forms | track-changes` plus
 * `allowPrint` / `allowCopy` — stores it per document session and pushes
 * the `WsEvent::RestrictionChange` frame the protection UI listens for.
 * Returns the canonical stored JSON.
 * @param {number} doc_handle
 * @param {string} json
 * @returns {string}
 */
export function setDocumentRestriction(doc_handle, json) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.setDocumentRestriction(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * Install the whole identity blob at once (the WO name of OO's
 * `asc_CUserInfo` constructor + `sendCommand` handshake). Accepts the
 * camelCase `WasmUserInfo` schema; returns the canonical blob.
 * @param {string} json
 * @returns {string}
 */
export function setUserInfo(json) {
    let deferred3_0;
    let deferred3_1;
    try {
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.setUserInfo(ptr0, len0);
        var ptr2 = ret[0];
        var len2 = ret[1];
        if (ret[3]) {
            ptr2 = 0; len2 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred3_0 = ptr2;
        deferred3_1 = len2;
        return getStringFromWasm0(ptr2, len2);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * Set the version-history blob for a handle (the `asc_CVersionHistory`
 * row, ORM-01/03). Accepts `{ entries: [{version, author, date, label}] }`
 * and returns the canonical stored JSON.
 * @param {number} doc_handle
 * @param {string} json
 * @returns {string}
 */
export function setVersionHistory(doc_handle, json) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.setVersionHistory(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * Install the JS callback that receives every pushed `WsEvent` frame as a
 * `{"event": "<snake_case variant>", "payload": {...}}` object.
 *
 * `editor.js` attaches its dispatcher here:
 * `wasm.set_event_sink((frame) => window.engineEventsSink(frame))`.
 * @param {Function} sink
 */
export function set_event_sink(sink) {
    wasm.set_event_sink(sink);
}

/**
 * Apply a FULL page-geometry record (points): the page box and the four margins. The
 * record drives every layout of this handle from now on AND is persisted into the
 * document's `sectPr` (`w:pgSz`/`w:pgMar`, twips), so a save/reload keeps the page
 * setup — nothing the dialogs show is ignored.
 * @param {number} doc_handle
 * @param {number} w
 * @param {number} h
 * @param {number} t
 * @param {number} b
 * @param {number} l
 * @param {number} r
 */
export function set_page_geometry(doc_handle, w, h, t, b, l, r) {
    const ret = wasm.set_page_geometry(doc_handle, w, h, t, b, l, r);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * The tuple path's persistence: derive the geometry record from the legacy
 * `(page_size, orientation, margin_pt)` tuple (the one table, layout.rs's
 * `PAGE_SIZES_PT`) and store + persist it exactly like [`set_page_geometry`] — the
 * quick page-setup buttons keep the record and the sectPr in sync with the tuple.
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 */
export function set_page_geometry_for_size(doc_handle, page_size, orientation, margin_pt) {
    const val3 = +doc_handle;
    const val4 = +margin_pt;
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.set_page_geometry_for_size(val3, ptr0, len0, ptr1, len1, val4);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Apply the binding gutter (points) of the handle's page setup — the Margins
 * dialog's Gutter field. The current geometry is kept and the gutter persists into
 * the document's `sectPr` (`w:pgMar/@w:gutter`), so a save/reload keeps it.
 * @param {number} doc_handle
 * @param {number} gutter_pt
 */
export function set_page_gutter(doc_handle, gutter_pt) {
    const ret = wasm.set_page_gutter(doc_handle, gutter_pt);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Apply the paper source (`w:paperSrc/@w:val` — the printer tray/bin id, 0 = the
 * default tray Word omits the element for) — the Page-size dialog's Paper-source
 * field. Persists into the document's `sectPr` like the rest of the page setup.
 * @param {number} doc_handle
 * @param {number} paper_src
 */
export function set_paper_source(doc_handle, paper_src) {
    const ret = wasm.set_paper_source(doc_handle, paper_src);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Set a property blob for the run/paragraph at the document cursor.
 *
 * `kind` selects the blob family (see `PROPERTY_KINDS`; case-insensitive,
 * a few OO aliases accepted). The JSON is validated against the
 * corresponding `Wasm*` struct; model-backed kinds (`run`, `paragraph`,
 * `border`, `color`) patch the document model at the cursor, and
 * store-backed kinds round-trip through the per-document property store.
 *
 * Returns the canonical JSON of the resulting state for that kind (what
 * `get_property` now returns).
 * @param {number} doc_handle
 * @param {string} kind
 * @param {string} json
 * @returns {string}
 */
export function set_property(doc_handle, kind, json) {
    let deferred5_0;
    let deferred5_1;
    try {
        const val3 = +doc_handle;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(kind, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.set_property(val3, ptr0, len0, ptr1, len1);
        var ptr4 = ret[0];
        var len4 = ret[1];
        if (ret[3]) {
            ptr4 = 0; len4 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred5_0 = ptr4;
        deferred5_1 = len4;
        return getStringFromWasm0(ptr4, len4);
    } finally {
        wasm.__wbindgen_free(deferred5_0, deferred5_1, 1);
    }
}

/**
 * Set the selection anchor (start of the selection). The head is the cursor;
 * extend by moving the cursor (Shift+arrows / mouse drag).
 * @param {number} doc_handle
 * @param {number} para
 * @param {number} char_idx
 */
export function set_selection_anchor(doc_handle, para, char_idx) {
    wasm.set_selection_anchor(doc_handle, para, char_idx);
}

/**
 * Formatting marks (Word's Show/Hide ¶): `true` paints a grey "·" in every space, a "→" in
 * every tab and a "¶" after each paragraph — painter overlays the next render adds; the
 * model and the layout never change.
 * @param {boolean} on
 */
export function set_show_marks(on) {
    wasm.set_show_marks(on);
}

/**
 * Add a word to the per-language user dictionary.
 *
 * Words added here are checked before the main dictionary.
 * This replaces the `localStorage`-backed user dict for WASM sessions.
 * @param {string} word
 * @param {string} lang
 */
export function spell_add_to_user_dict(word, lang) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(word, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    wasm.spell_add_to_user_dict(ptr0, len0, ptr1, len1);
}

/**
 * Check a text segment and return all misspelled words with positions.
 *
 * Scans `text` for word boundaries (ASCII letters + common accented Latin),
 * checks each word, and returns a JSON array of misspelling results:
 * ```json
 * [{"word":"helo","offset":5,"suggestions":["hello"]}]
 * ```
 *
 * # Example
 * ```javascript
 * const results = spell_check_text('The quick brown fox jumped over the lazzy dog', 'en-US');
 * ```
 * @param {string} text
 * @param {string} lang
 * @returns {string}
 */
export function spell_check_text(text, lang) {
    let deferred3_0;
    let deferred3_1;
    try {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(text, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.spell_check_text(ptr0, len0, ptr1, len1);
        deferred3_0 = ret[0];
        deferred3_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * OO `asc_onSpellCheckVariantsFound` (P3-E01): compute the correction
 * variants for `word` in `lang`, push the `WsEvent::SpellCheckVariants`
 * frame through the event sink (see `set_event_sink`), and return the
 * variants as a JSON array — the push frame and `spell_suggest`'s
 * pull-compatible return in one call.
 *
 * The frame is pushed even for an empty variant list (correct word, or no
 * dictionary loaded — both fail open) so the UI can clear a stale
 * suggestion menu.
 *
 * # Example
 * ```javascript
 * const variants = spell_check_variants('helo', 'en-US');
 * // => '["hello"]' plus one {"event":"spell_check_variants", ...} frame
 * ```
 * @param {string} word
 * @param {string} lang
 * @returns {string}
 */
export function spell_check_variants(word, lang) {
    let deferred3_0;
    let deferred3_1;
    try {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(word, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.spell_check_variants(ptr0, len0, ptr1, len1);
        deferred3_0 = ret[0];
        deferred3_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * Check if a single word is correctly spelled.
 *
 * Returns `true` if the word is in the dictionary (case-insensitive) or in
 * the per-language user dictionary. Returns `true` if no dictionary is loaded
 * (fail-open, never blocks typing).
 *
 * # Example
 * ```javascript
 * spell_check_word('hello', 'en-US'); // true
 * spell_check_word('helo',  'en-US'); // false
 * ```
 * @param {string} word
 * @param {string} lang
 * @returns {boolean}
 */
export function spell_check_word(word, lang) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passStringToWasm0(word, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.spell_check_word(ptr0, len0, ptr1, len1);
    return ret !== 0;
}

/**
 * Find hyphenation points in a word.
 *
 * Returns a JSON array of character indices after which hyphens may be
 * inserted. E.g. `"project"` → `[4]` meaning `proj-ect`.
 *
 * Requires `spell_load_hyphenation` to have been called for the language.
 * Returns an empty array if no hyphenation dict is loaded.
 *
 * # Example
 * ```javascript
 * spell_hyphenate('project', 'en-US'); // => '[4]'
 * ```
 * @param {string} word
 * @param {string} lang
 * @returns {string}
 */
export function spell_hyphenate(word, lang) {
    let deferred3_0;
    let deferred3_1;
    try {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(word, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.spell_hyphenate(ptr0, len0, ptr1, len1);
        deferred3_0 = ret[0];
        deferred3_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

/**
 * Load a Hunspell dictionary for a given language.
 *
 * Parses the `.aff` and `.dic` bytes using `wo-spell`, builds the expanded
 * dictionary and suggestion engine, and stores them under `lang`.
 *
 * # Arguments
 * * `aff_bytes` — Raw `.aff` file content (UTF-8).
 * * `dic_bytes` — Raw `.dic` file content (UTF-8).
 * * `lang` — Language tag (e.g. `"en-US", "de-DE"`).
 *
 * # Returns
 * Ok on success, error string on parse failure.
 *
 * # Example (JavaScript)
 * ```javascript
 * const aff = await fetch('/dictionaries/en-US.aff').then(r => r.arrayBuffer());
 * const dic = await fetch('/dictionaries/en-US.dic').then(r => r.arrayBuffer());
 * spell_load_dictionary(new Uint8Array(aff), new Uint8Array(dic), 'en-US');
 * ```
 * @param {Uint8Array | number[]} aff_bytes
 * @param {Uint8Array | number[]} dic_bytes
 * @param {string} lang
 */
export function spell_load_dictionary(aff_bytes, dic_bytes, lang) {
    let ptr0, len0, ptr1, len1, ptr2, len2;
    try {
        ptr0 = passArray8ToWasm0(aff_bytes, wasm.__wbindgen_malloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passArray8ToWasm0(dic_bytes, wasm.__wbindgen_malloc);
        len1 = WASM_VECTOR_LEN;
        ptr2 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len2 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.spell_load_dictionary(ptr0, len0, ptr1, len1, ptr2, len2);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Load a hyphenation dictionary for a given language.
 *
 * Parses TEX hyphenation pattern bytes and stores the hyphenator under `lang`.
 * After loading, call `spell_hyphenate` to find hyphenation points.
 *
 * # Arguments
 * * `hyph_bytes` — Raw hyphenation pattern file content (UTF-8).
 * * `lang` — Language tag.
 *
 * # Returns
 * Ok on success, error string on parse failure.
 * @param {Uint8Array | number[]} hyph_bytes
 * @param {string} lang
 */
export function spell_load_hyphenation(hyph_bytes, lang) {
    let ptr0, len0, ptr1, len1;
    try {
        ptr0 = passArray8ToWasm0(hyph_bytes, wasm.__wbindgen_malloc);
        len0 = WASM_VECTOR_LEN;
        ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        len1 = WASM_VECTOR_LEN;
    } catch (e) {
        if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
        if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
        throw e;
    }
    const ret = wasm.spell_load_hyphenation(ptr0, len0, ptr1, len1);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Release a spellchecker dictionary and its user words.
 *
 * Frees the dictionary, suggester, hyphenator, and user dict for the
 * given language. Call this when switching languages to free memory.
 * @param {string} lang
 */
export function spell_release(lang) {
    const ptr0 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.spell_release(ptr0, len0);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

/**
 * Get spelling suggestions for a misspelled word.
 *
 * Returns a JSON array of suggestion strings (up to 8). Returns an empty
 * array if the word is correct or no dictionary is loaded.
 *
 * # Example
 * ```javascript
 * const suggestions = spell_suggest('helo', 'en-US');
 * // => '["hello"]'
 * ```
 * @param {string} word
 * @param {string} lang
 * @returns {string}
 */
export function spell_suggest(word, lang) {
    let deferred3_0;
    let deferred3_1;
    try {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(word, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(lang, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.spell_suggest(ptr0, len0, ptr1, len1);
        deferred3_0 = ret[0];
        deferred3_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
    }
}

export function start() {
    wasm.start();
}

/**
 * The shape `{"rows":R,"cols":C,"paragraphs":P}` the op WOULD build from the current
 * selection with `value` — the dialog's Rows field and the host's status line. The same
 * parser and plan as the op (one truth); the document is read, never touched.
 * @param {number} doc_handle
 * @param {string} value
 * @returns {string}
 */
export function text_to_table_shape(doc_handle, value) {
    let deferred4_0;
    let deferred4_1;
    try {
        const val2 = +doc_handle;
        const ptr0 = passStringToWasm0(value, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.text_to_table_shape(val2, ptr0, len0);
        var ptr3 = ret[0];
        var len3 = ret[1];
        if (ret[3]) {
            ptr3 = 0; len3 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred4_0 = ptr3;
        deferred4_1 = len3;
        return getStringFromWasm0(ptr3, len3);
    } finally {
        wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
    }
}

/**
 * The document's TOC entries with their two-pass page numbers:
 * `[{"text":…, "level":…, "page":…}, …]` in document order — what the TOC builder's
 * pass 1 measures for the headings.
 * @param {number} doc_handle
 * @returns {string}
 */
export function toc_page_numbers(doc_handle) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ret = wasm.toc_page_numbers(doc_handle);
        var ptr1 = ret[0];
        var len1 = ret[1];
        if (ret[3]) {
            ptr1 = 0; len1 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred2_0 = ptr1;
        deferred2_1 = len1;
        return getStringFromWasm0(ptr1, len1);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Undo the last edit. Returns the new layout JSON, or "{}" when nothing to undo.
 * @param {number} doc_handle
 * @param {string} page_size
 * @param {string} orientation
 * @param {number} margin_pt
 * @returns {string}
 */
export function undo(doc_handle, page_size, orientation, margin_pt) {
    let deferred6_0;
    let deferred6_1;
    try {
        const val3 = +doc_handle;
        const val4 = +margin_pt;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(page_size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(orientation, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.undo(val3, ptr0, len0, ptr1, len1, val4);
        var ptr5 = ret[0];
        var len5 = ret[1];
        if (ret[3]) {
            ptr5 = 0; len5 = 0;
            throw takeFromExternrefTable0(ret[2]);
        }
        deferred6_0 = ptr5;
        deferred6_1 = len5;
        return getStringFromWasm0(ptr5, len5);
    } finally {
        wasm.__wbindgen_free(deferred6_0, deferred6_1, 1);
    }
}

/**
 * Gate hook: inspect the APP's document through the engine — `runfmt` (formatting at the caret,
 * as the engine reports it), `selected` (selection text), `dark` (ink on page 0), `bookmarks`
 * (the engine's bookmark catalogue). What the
 * pixels and the ribbon claim can then be checked against the engine's own state.
 * camelCase on purpose: JS-facing name (gates call `window.woProbe`).
 * @param {string} what
 * @returns {string}
 */
export function woProbe(what) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ptr0 = passStringToWasm0(what, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.woProbe(ptr0, len0);
        deferred2_0 = ret[0];
        deferred2_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

/**
 * Gate hook: run bold through the engine. With `use_app_doc` it exercises the APP's document
 * handle (the one the ribbon's click handler uses) instead of a fresh one — separates
 * "the engine call crashes" from "the app's document handle is bad".
 * camelCase on purpose: it is a JS-facing name (the gate calls `window.woProbeBold`).
 * @param {boolean} use_app_doc
 * @returns {string}
 */
export function woProbeBold(use_app_doc) {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.woProbeBold(use_app_doc);
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

/**
 * Host hook: flip chart selection (X-CHART-WIRE). Shows the Chart Design tab — the chart's
 * contextual tab (`when: ctx.chartSelected`) — while a chart is selected; hides it again on
 * the deselect (any click that is not on the chart).
 * @param {boolean} on
 */
export function woSetChartSelected(on) {
    wasm.woSetChartSelected(on);
}

/**
 * Host hook: flip edit mode. Hides the Insert/Draw/Layout tabs (their `when: ctx.isEditMode`);
 * while off, typing, paste and the editing engine commands are refused.
 * @param {boolean} on
 */
export function woSetEditMode(on) {
    wasm.woSetEditMode(on);
}
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg___wbindgen_debug_string_f249a2a76caa9a55: function(arg0, arg1) {
            const ret = debugString(arg1);
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg___wbindgen_is_falsy_d864b623500ae65d: function(arg0) {
            const ret = !arg0;
            return ret;
        },
        __wbg___wbindgen_is_function_741ff2bb612836f5: function(arg0) {
            const ret = typeof(arg0) === 'function';
            return ret;
        },
        __wbg___wbindgen_is_null_c22311b1cc228e3a: function(arg0) {
            const ret = arg0 === null;
            return ret;
        },
        __wbg___wbindgen_is_string_fc456fee5d3317de: function(arg0) {
            const ret = typeof(arg0) === 'string';
            return ret;
        },
        __wbg___wbindgen_is_undefined_be5b34249ff1fc15: function(arg0) {
            const ret = arg0 === undefined;
            return ret;
        },
        __wbg___wbindgen_number_get_934b640d0889af78: function(arg0, arg1) {
            const obj = arg1;
            const ret = typeof(obj) === 'number' ? obj : undefined;
            getDataViewMemory0().setFloat64((arg0 >>> 0) + 8 * 1, isLikeNone(ret) ? 0 : ret, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, !isLikeNone(ret), true);
        },
        __wbg___wbindgen_string_get_7ce8eee7fd327545: function(arg0, arg1) {
            const obj = arg1;
            const ret = typeof(obj) === 'string' ? obj : undefined;
            var ptr1 = isLikeNone(ret) ? 0 : passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg___wbindgen_throw_4c88d8bf264fd984: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbg__wbg_cb_unref_09736879a3f67559: function(arg0) {
            arg0._wbg_cb_unref();
        },
        __wbg_activeElement_6c30fe7fda33ef51: function(arg0) {
            const ret = arg0.activeElement;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_addEventListener_847fd86b8c33ec43: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            arg0.addEventListener(getStringFromWasm0(arg1, arg2), arg3);
        }, arguments); },
        __wbg_add_cf82c8d153d93ae1: function() { return handleError(function (arg0, arg1, arg2) {
            arg0.add(getStringFromWasm0(arg1, arg2));
        }, arguments); },
        __wbg_altKey_423da1d67b588078: function(arg0) {
            const ret = arg0.altKey;
            return ret;
        },
        __wbg_appendChild_dbf7ad2f48413560: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.appendChild(arg1);
            return ret;
        }, arguments); },
        __wbg_arrayBuffer_2c99a9ba14ba536c: function() { return handleError(function (arg0) {
            const ret = arg0.arrayBuffer();
            return ret;
        }, arguments); },
        __wbg_beginPath_ab690dc0c7efe6dc: function(arg0) {
            arg0.beginPath();
        },
        __wbg_body_5f971cbc6950ca4f: function(arg0) {
            const ret = arg0.body;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_bottom_fd840749aac1de6e: function(arg0) {
            const ret = arg0.bottom;
            return ret;
        },
        __wbg_buffer_aca05a93c046db1a: function(arg0) {
            const ret = arg0.buffer;
            return ret;
        },
        __wbg_buttons_6c3569a451cd3176: function(arg0) {
            const ret = arg0.buttons;
            return ret;
        },
        __wbg_byobRequest_18280c78e462544c: function(arg0) {
            const ret = arg0.byobRequest;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_byteLength_c5f3c188d5252e5b: function(arg0) {
            const ret = arg0.byteLength;
            return ret;
        },
        __wbg_byteOffset_63cdc7b38f33a45e: function(arg0) {
            const ret = arg0.byteOffset;
            return ret;
        },
        __wbg_call_40b008ba32f73991: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.call(arg1);
            return ret;
        }, arguments); },
        __wbg_call_a410eb4b59ed5965: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.call(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_call_fc92fee6137d452d: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg0.call(arg1, arg2, arg3);
            return ret;
        }, arguments); },
        __wbg_cancelBubble_1164dd588f0c3481: function(arg0) {
            const ret = arg0.cancelBubble;
            return ret;
        },
        __wbg_checked_3f95ede4ece3a2c2: function(arg0) {
            const ret = arg0.checked;
            return ret;
        },
        __wbg_classList_97e966c261669b85: function(arg0) {
            const ret = arg0.classList;
            return ret;
        },
        __wbg_clearInterval_75e54e39df78e754: function(arg0, arg1) {
            arg0.clearInterval(arg1);
        },
        __wbg_clearRect_428f96a6ba73b2f4: function(arg0, arg1, arg2, arg3, arg4) {
            arg0.clearRect(arg1, arg2, arg3, arg4);
        },
        __wbg_click_c6eff13daacf9806: function(arg0) {
            arg0.click();
        },
        __wbg_clientHeight_b40e8971aed9fa2b: function(arg0) {
            const ret = arg0.clientHeight;
            return ret;
        },
        __wbg_clientWidth_269ea87f17b863bf: function(arg0) {
            const ret = arg0.clientWidth;
            return ret;
        },
        __wbg_clientX_7207eed549b03753: function(arg0) {
            const ret = arg0.clientX;
            return ret;
        },
        __wbg_clientY_3371139730cd6f74: function(arg0) {
            const ret = arg0.clientY;
            return ret;
        },
        __wbg_clipboardData_40289949920202d6: function(arg0) {
            const ret = arg0.clipboardData;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_clipboard_047ad3d952a13066: function(arg0) {
            const ret = arg0.clipboard;
            return ret;
        },
        __wbg_cloneNode_36b90700fd8dbbb0: function() { return handleError(function (arg0) {
            const ret = arg0.cloneNode();
            return ret;
        }, arguments); },
        __wbg_cloneNode_70249c8beed88ee3: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.cloneNode(arg1 !== 0);
            return ret;
        }, arguments); },
        __wbg_close_294d3f727cb7a844: function() { return handleError(function (arg0) {
            arg0.close();
        }, arguments); },
        __wbg_close_bf94aa7e38b9a94b: function() { return handleError(function (arg0) {
            arg0.close();
        }, arguments); },
        __wbg_closest_39824b16065066bc: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.closest(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_composedPath_99300fc960717ac7: function(arg0) {
            const ret = arg0.composedPath();
            return ret;
        },
        __wbg_construct_8670bb4c2b062969: function() { return handleError(function (arg0, arg1) {
            const ret = Reflect.construct(arg0, arg1);
            return ret;
        }, arguments); },
        __wbg_contains_e732af46e8cdbd31: function(arg0, arg1, arg2) {
            const ret = arg0.contains(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_content_6fed93ca1fd29f06: function(arg0) {
            const ret = arg0.content;
            return ret;
        },
        __wbg_createComment_bf8f324d5ce3d460: function(arg0, arg1, arg2) {
            const ret = arg0.createComment(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_createElementNS_2f7464180077e8e4: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            const ret = arg0.createElementNS(arg1 === 0 ? undefined : getStringFromWasm0(arg1, arg2), getStringFromWasm0(arg3, arg4));
            return ret;
        }, arguments); },
        __wbg_createElement_de4a31ed2fb252be: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.createElement(getStringFromWasm0(arg1, arg2));
            return ret;
        }, arguments); },
        __wbg_createTextNode_2b48c3fc75dfcc67: function(arg0, arg1, arg2) {
            const ret = arg0.createTextNode(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_ctrlKey_b7978e4cf78dc62b: function(arg0) {
            const ret = arg0.ctrlKey;
            return ret;
        },
        __wbg_data_6419bc2d9a3951a4: function(arg0, arg1) {
            const ret = arg1.data;
            var ptr1 = isLikeNone(ret) ? 0 : passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_data_c7e5e8500f1bca2f: function(arg0) {
            const ret = arg0.data;
            return ret;
        },
        __wbg_data_fb9a3ebd8ff4b3fd: function(arg0, arg1) {
            const ret = arg1.data;
            var ptr1 = isLikeNone(ret) ? 0 : passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_decodeURIComponent_ccd4273738eaf684: function() { return handleError(function (arg0, arg1) {
            const ret = decodeURIComponent(getStringFromWasm0(arg0, arg1));
            return ret;
        }, arguments); },
        __wbg_deleteProperty_3ad7a085da623822: function() { return handleError(function (arg0, arg1) {
            const ret = Reflect.deleteProperty(arg0, arg1);
            return ret;
        }, arguments); },
        __wbg_disabled_3243cdd3ee5ed674: function(arg0) {
            const ret = arg0.disabled;
            return ret;
        },
        __wbg_disabled_58540afcea424b20: function(arg0) {
            const ret = arg0.disabled;
            return ret;
        },
        __wbg_disabled_c90034232c07f7eb: function(arg0) {
            const ret = arg0.disabled;
            return ret;
        },
        __wbg_documentElement_5e44e37dd0181a81: function(arg0) {
            const ret = arg0.documentElement;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_document_3b5c3071b43e97ee: function(arg0) {
            const ret = arg0.document;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_enqueue_c11626eae1c54509: function() { return handleError(function (arg0, arg1) {
            arg0.enqueue(arg1);
        }, arguments); },
        __wbg_error_757e9472f8410341: function(arg0, arg1) {
            let deferred0_0;
            let deferred0_1;
            try {
                deferred0_0 = arg0;
                deferred0_1 = arg1;
                console.error(getStringFromWasm0(arg0, arg1));
            } finally {
                wasm.__wbindgen_free(deferred0_0, deferred0_1, 1);
            }
        },
        __wbg_fetch_858ffa201963e190: function(arg0, arg1) {
            const ret = arg0.fetch(arg1);
            return ret;
        },
        __wbg_firstChild_8ba00f6fe3423297: function(arg0) {
            const ret = arg0.firstChild;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_firstElementChild_a60f6eaf7d453487: function(arg0) {
            const ret = arg0.firstElementChild;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_focus_d5e2fdbdb56416f0: function() { return handleError(function (arg0) {
            arg0.focus();
        }, arguments); },
        __wbg_getAttribute_c7b80d4010284561: function(arg0, arg1, arg2, arg3) {
            const ret = arg1.getAttribute(getStringFromWasm0(arg2, arg3));
            var ptr1 = isLikeNone(ret) ? 0 : passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_getBoundingClientRect_329ca748ec918b0c: function(arg0) {
            const ret = arg0.getBoundingClientRect();
            return ret;
        },
        __wbg_getComputedStyle_3be93eadae0000a9: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.getComputedStyle(arg1);
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_getContext_d93f904b714852ae: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.getContext(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_getData_a7ee5645c60062ce: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg1.getData(getStringFromWasm0(arg2, arg3));
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        }, arguments); },
        __wbg_getDate_a44b5f4a8c42a3c3: function(arg0) {
            const ret = arg0.getDate();
            return ret;
        },
        __wbg_getDay_0ea3aef4bf721d1c: function(arg0) {
            const ret = arg0.getDay();
            return ret;
        },
        __wbg_getElementById_7ee213db584f37b0: function(arg0, arg1, arg2) {
            const ret = arg0.getElementById(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_getElementsByClassName_f20245af560c7912: function(arg0, arg1, arg2) {
            const ret = arg0.getElementsByClassName(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_getFullYear_94114da14f235fca: function(arg0) {
            const ret = arg0.getFullYear();
            return ret;
        },
        __wbg_getHours_d55d13f9f95415bb: function(arg0) {
            const ret = arg0.getHours();
            return ret;
        },
        __wbg_getMinutes_d0d71c490ef83b47: function(arg0) {
            const ret = arg0.getMinutes();
            return ret;
        },
        __wbg_getMonth_a4698d688e95d9bd: function(arg0) {
            const ret = arg0.getMonth();
            return ret;
        },
        __wbg_getPropertyValue_c0aae8b8341401f1: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg1.getPropertyValue(getStringFromWasm0(arg2, arg3));
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        }, arguments); },
        __wbg_getSeconds_7143dabeecfaf7d1: function(arg0) {
            const ret = arg0.getSeconds();
            return ret;
        },
        __wbg_get_2080c49015e35254: function() { return handleError(function (arg0, arg1) {
            const ret = Reflect.get(arg0, arg1);
            return ret;
        }, arguments); },
        __wbg_get_d7176cfb76d71114: function(arg0, arg1) {
            const ret = arg0[arg1 >>> 0];
            return ret;
        },
        __wbg_height_ac6f1c3f49c13fe2: function(arg0) {
            const ret = arg0.height;
            return ret;
        },
        __wbg_height_ce5f2b5901ba05ab: function(arg0) {
            const ret = arg0.height;
            return ret;
        },
        __wbg_host_64d73c152c626ec8: function(arg0) {
            const ret = arg0.host;
            return ret;
        },
        __wbg_innerHeight_63bad5524492f70a: function() { return handleError(function (arg0) {
            const ret = arg0.innerHeight;
            return ret;
        }, arguments); },
        __wbg_innerWidth_3bc249efddc56481: function() { return handleError(function (arg0) {
            const ret = arg0.innerWidth;
            return ret;
        }, arguments); },
        __wbg_inputType_871ec3c14b5b9f6a: function(arg0, arg1) {
            const ret = arg1.inputType;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_insertBefore_10ab0c19b463c12b: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.insertBefore(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_instanceof_CanvasRenderingContext2d_72a60be8aaadecab: function(arg0) {
            let result;
            try {
                result = arg0 instanceof CanvasRenderingContext2D;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Element_05dbb22ded594343: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Element;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_HtmlButtonElement_93428181d178bf77: function(arg0) {
            let result;
            try {
                result = arg0 instanceof HTMLButtonElement;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_HtmlCanvasElement_89f280683e987b9e: function(arg0) {
            let result;
            try {
                result = arg0 instanceof HTMLCanvasElement;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_HtmlElement_ea32ea7121e0a496: function(arg0) {
            let result;
            try {
                result = arg0 instanceof HTMLElement;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_HtmlInputElement_28751c98d77a5a65: function(arg0) {
            let result;
            try {
                result = arg0 instanceof HTMLInputElement;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_HtmlSelectElement_e8e746c4e56224c9: function(arg0) {
            let result;
            try {
                result = arg0 instanceof HTMLSelectElement;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_HtmlTextAreaElement_37c6efee878106d5: function(arg0) {
            let result;
            try {
                result = arg0 instanceof HTMLTextAreaElement;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_KeyboardEvent_c9280788b471ab5f: function(arg0) {
            let result;
            try {
                result = arg0 instanceof KeyboardEvent;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Node_01bbf5179851b46b: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Node;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Response_5b0b4f7f1daeae51: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Response;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_ShadowRoot_cd78159e03fed884: function(arg0) {
            let result;
            try {
                result = arg0 instanceof ShadowRoot;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Window_5cf453f5639aa1a2: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Window;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_isComposing_4b9450ae90c4e806: function(arg0) {
            const ret = arg0.isComposing;
            return ret;
        },
        __wbg_isComposing_b1e74068b6ff27e2: function(arg0) {
            const ret = arg0.isComposing;
            return ret;
        },
        __wbg_isSameNode_1eda96b84821596e: function(arg0, arg1) {
            const ret = arg0.isSameNode(arg1);
            return ret;
        },
        __wbg_is_2248ff2b575d60c7: function(arg0, arg1) {
            const ret = Object.is(arg0, arg1);
            return ret;
        },
        __wbg_key_76125a528069feff: function(arg0, arg1) {
            const ret = arg1.key;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_left_9df47701ff317a35: function(arg0) {
            const ret = arg0.left;
            return ret;
        },
        __wbg_length_186163212ffe79c3: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_length_9f82f041dce0ac51: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_lineTo_91262b25fb37c461: function(arg0, arg1, arg2) {
            arg0.lineTo(arg1, arg2);
        },
        __wbg_location_7320782274fc691b: function(arg0) {
            const ret = arg0.location;
            return ret;
        },
        __wbg_metaKey_33c588e07fd74724: function(arg0) {
            const ret = arg0.metaKey;
            return ret;
        },
        __wbg_moveTo_b4cd3b0b7e1585a5: function(arg0, arg1, arg2) {
            arg0.moveTo(arg1, arg2);
        },
        __wbg_navigator_c17f443a6fe5d38d: function(arg0) {
            const ret = arg0.navigator;
            return ret;
        },
        __wbg_new_0_36d738a0c8cfac43: function() {
            const ret = new Date();
            return ret;
        },
        __wbg_new_13de428334042d26: function(arg0) {
            const ret = new Uint8Array(arg0);
            return ret;
        },
        __wbg_new_277c27c26f94cbc2: function() { return handleError(function () {
            const ret = new Headers();
            return ret;
        }, arguments); },
        __wbg_new_37eb45aaf5eeb820: function() {
            const ret = new Array();
            return ret;
        },
        __wbg_new_787b9fb330d55d78: function(arg0, arg1) {
            const ret = new Error(getStringFromWasm0(arg0, arg1));
            return ret;
        },
        __wbg_new_bb74001155cb8ca8: function() {
            const ret = new Error();
            return ret;
        },
        __wbg_new_cd4348290afae586: function() {
            const ret = new Object();
            return ret;
        },
        __wbg_new_d72daa1c90ded389: function() { return handleError(function (arg0, arg1) {
            const ret = new WebSocket(getStringFromWasm0(arg0, arg1));
            return ret;
        }, arguments); },
        __wbg_new_from_slice_b8daf545a41c6aa0: function(arg0, arg1) {
            const ret = new Uint8Array(getArrayU8FromWasm0(arg0, arg1));
            return ret;
        },
        __wbg_new_no_args_7dba612d766302e4: function(arg0, arg1) {
            const ret = new Function(getStringFromWasm0(arg0, arg1));
            return ret;
        },
        __wbg_new_typed_e09da9dae6ee5935: function(arg0, arg1) {
            try {
                var state0 = {a: arg0, b: arg1};
                var cb0 = (arg0, arg1) => {
                    const a = state0.a;
                    state0.a = 0;
                    try {
                        return wasm_bindgen_535308e7cad58147___convert__closures_____invoke___js_sys_43f7aebac7fbdb72___Function_fn_wasm_bindgen_535308e7cad58147___JsValue_____wasm_bindgen_535308e7cad58147___sys__Undefined___js_sys_43f7aebac7fbdb72___Function_fn_wasm_bindgen_535308e7cad58147___JsValue_____wasm_bindgen_535308e7cad58147___sys__Undefined_______true_(a, state0.b, arg0, arg1);
                    } finally {
                        state0.a = a;
                    }
                };
                const ret = new Promise(cb0);
                return ret;
            } finally {
                state0.a = 0;
            }
        },
        __wbg_new_with_byte_offset_and_length_3cd32055a417f095: function(arg0, arg1, arg2) {
            const ret = new Uint8Array(arg0, arg1 >>> 0, arg2 >>> 0);
            return ret;
        },
        __wbg_new_with_str_and_init_d9f6b5611184e16b: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = new Request(getStringFromWasm0(arg0, arg1), arg2);
            return ret;
        }, arguments); },
        __wbg_new_with_u8_clamped_array_and_sh_e5d757b60792d996: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = new ImageData(getClampedArrayU8FromWasm0(arg0, arg1), arg2 >>> 0, arg3 >>> 0);
            return ret;
        }, arguments); },
        __wbg_new_with_u8_clamped_array_f84e0add3d32edc3: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = new ImageData(getClampedArrayU8FromWasm0(arg0, arg1), arg2 >>> 0);
            return ret;
        }, arguments); },
        __wbg_nextElementSibling_758a2a7370bec999: function(arg0) {
            const ret = arg0.nextElementSibling;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_now_463ac581d2fc7ea3: function() {
            const ret = Date.now();
            return ret;
        },
        __wbg_ok_670a05555db5f713: function(arg0) {
            const ret = arg0.ok;
            return ret;
        },
        __wbg_origin_dafa41a3ee9236b1: function() { return handleError(function (arg0, arg1) {
            const ret = arg1.origin;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        }, arguments); },
        __wbg_parentElement_300cdd39ce1d95f8: function(arg0) {
            const ret = arg0.parentElement;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_parentNode_fe15bcc26df42856: function(arg0) {
            const ret = arg0.parentNode;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_parse_c3f72b5a24f83c01: function() { return handleError(function (arg0, arg1) {
            const ret = JSON.parse(getStringFromWasm0(arg0, arg1));
            return ret;
        }, arguments); },
        __wbg_preventDefault_cfb06b02e7406899: function(arg0) {
            arg0.preventDefault();
        },
        __wbg_prototypesetcall_13162965d1fe7aa3: function(arg0, arg1, arg2) {
            Uint8Array.prototype.set.call(getArrayU8FromWasm0(arg0, arg1), arg2);
        },
        __wbg_push_c9f4893fc209f768: function(arg0, arg1) {
            const ret = arg0.push(arg1);
            return ret;
        },
        __wbg_putImageData_4c8f5c533216d0a0: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            arg0.putImageData(arg1, arg2, arg3);
        }, arguments); },
        __wbg_querySelector_1555c239948f2bf0: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.querySelector(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_querySelector_72201b7c62dc196b: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.querySelector(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_queueMicrotask_1e8503a8a690f0a3: function(arg0) {
            const ret = arg0.queueMicrotask;
            return ret;
        },
        __wbg_queueMicrotask_4a1a4d8dd332373b: function(arg0) {
            queueMicrotask(arg0);
        },
        __wbg_random_df36b90cd78a7d54: function() {
            const ret = Math.random();
            return ret;
        },
        __wbg_readText_1051d0e10eea3089: function(arg0) {
            const ret = arg0.readText();
            return ret;
        },
        __wbg_readyState_039bc047141a5f6d: function(arg0) {
            const ret = arg0.readyState;
            return ret;
        },
        __wbg_removeAttribute_735f25a801a701e1: function() { return handleError(function (arg0, arg1, arg2) {
            arg0.removeAttribute(getStringFromWasm0(arg1, arg2));
        }, arguments); },
        __wbg_removeChild_d2dc6fc1d6db896b: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.removeChild(arg1);
            return ret;
        }, arguments); },
        __wbg_removeEventListener_4e20bd5fac3de092: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            arg0.removeEventListener(getStringFromWasm0(arg1, arg2), arg3);
        }, arguments); },
        __wbg_remove_12e9b1deffec7d2f: function() { return handleError(function (arg0, arg1, arg2) {
            arg0.remove(getStringFromWasm0(arg1, arg2));
        }, arguments); },
        __wbg_remove_8228e91d7ddbc755: function(arg0) {
            arg0.remove();
        },
        __wbg_remove_b28d816f9e896ff9: function(arg0) {
            arg0.remove();
        },
        __wbg_requestAnimationFrame_9ba49d36a19ca83c: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.requestAnimationFrame(arg1);
            return ret;
        }, arguments); },
        __wbg_resolve_dbf78ab4942478b0: function(arg0) {
            const ret = Promise.resolve(arg0);
            return ret;
        },
        __wbg_respond_d97c023ee981d1f5: function() { return handleError(function (arg0, arg1) {
            arg0.respond(arg1 >>> 0);
        }, arguments); },
        __wbg_scrollIntoView_e87dbe8c70be0efb: function(arg0) {
            arg0.scrollIntoView();
        },
        __wbg_search_b8ba44c19bb02b19: function() { return handleError(function (arg0, arg1) {
            const ret = arg1.search;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        }, arguments); },
        __wbg_send_cd51063ca1be4d0f: function() { return handleError(function (arg0, arg1, arg2) {
            arg0.send(getStringFromWasm0(arg1, arg2));
        }, arguments); },
        __wbg_setAttribute_f75317b2b5cabfb4: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            arg0.setAttribute(getStringFromWasm0(arg1, arg2), getStringFromWasm0(arg3, arg4));
        }, arguments); },
        __wbg_setData_ee4b069576146f33: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            arg0.setData(getStringFromWasm0(arg1, arg2), getStringFromWasm0(arg3, arg4));
        }, arguments); },
        __wbg_setInterval_1da2f113c48389af: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.setInterval(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_setInterval_996b1151351e39ad: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            const ret = arg0.setInterval(arg1, arg2, ...(arg3));
            return ret;
        }, arguments); },
        __wbg_setProperty_3fe74e09d53acb0b: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            arg0.setProperty(getStringFromWasm0(arg1, arg2), getStringFromWasm0(arg3, arg4));
        }, arguments); },
        __wbg_setTimeout_9ef22b48643bd7de: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.setTimeout(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_setTransform_ee8f5d076fcdec0f: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5, arg6) {
            arg0.setTransform(arg1, arg2, arg3, arg4, arg5, arg6);
        }, arguments); },
        __wbg_set_2793479888329cb6: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = Reflect.set(arg0, arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_set_accept_8ad7f3a78821b29a: function(arg0, arg1, arg2) {
            arg0.accept = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_bcb0ec2400cfa22e: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            arg0.set(getStringFromWasm0(arg1, arg2), getStringFromWasm0(arg3, arg4));
        }, arguments); },
        __wbg_set_binaryType_d5b4dafd0f127fb2: function(arg0, arg1) {
            arg0.binaryType = __wbindgen_enum_BinaryType[arg1];
        },
        __wbg_set_body_877d5251e78ca815: function(arg0, arg1) {
            arg0.body = arg1;
        },
        __wbg_set_feb3714f475485ba: function(arg0, arg1, arg2) {
            arg0.set(getArrayU8FromWasm0(arg1, arg2));
        },
        __wbg_set_headers_6d75a7df4eb22716: function(arg0, arg1) {
            arg0.headers = arg1;
        },
        __wbg_set_height_ae0610d318c3428c: function(arg0, arg1) {
            arg0.height = arg1 >>> 0;
        },
        __wbg_set_innerHTML_a9d3a267967b5117: function(arg0, arg1, arg2) {
            arg0.innerHTML = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_lineWidth_12f039d09cd36dad: function(arg0, arg1) {
            arg0.lineWidth = arg1;
        },
        __wbg_set_method_639e69af35614d36: function(arg0, arg1, arg2) {
            arg0.method = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_nodeValue_7e9217115013d873: function(arg0, arg1, arg2) {
            arg0.nodeValue = arg1 === 0 ? undefined : getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_onclose_078935cf8d0fb024: function(arg0, arg1) {
            arg0.onclose = arg1;
        },
        __wbg_set_onerror_f7f089f7f059501c: function(arg0, arg1) {
            arg0.onerror = arg1;
        },
        __wbg_set_onmessage_26abc49cfa5f9ffc: function(arg0, arg1) {
            arg0.onmessage = arg1;
        },
        __wbg_set_strokeStyle_c0ecdaf8c4f0942f: function(arg0, arg1) {
            arg0.strokeStyle = arg1;
        },
        __wbg_set_textContent_0177b2a6d9293c2c: function(arg0, arg1, arg2) {
            arg0.textContent = arg1 === 0 ? undefined : getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_type_9f32b0fcce9b6bbd: function(arg0, arg1, arg2) {
            arg0.type = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_value_651c5a714f0a7b56: function(arg0, arg1, arg2) {
            arg0.value = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_value_de138fbebedf43d3: function(arg0, arg1, arg2) {
            arg0.value = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_width_5f89a551b5472887: function(arg0, arg1) {
            arg0.width = arg1 >>> 0;
        },
        __wbg_shiftKey_6a84be2563ae8a55: function(arg0) {
            const ret = arg0.shiftKey;
            return ret;
        },
        __wbg_shiftKey_a6ce93ef743d5834: function(arg0) {
            const ret = arg0.shiftKey;
            return ret;
        },
        __wbg_stack_575c4e0918581b9c: function(arg0, arg1) {
            const ret = arg1.stack;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_static_accessor_GLOBAL_THIS_003ee833af9699fc: function() {
            const ret = typeof globalThis === 'undefined' ? undefined : globalThis;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_GLOBAL_e4293fb22cbe77da: function() {
            const ret = typeof global === 'undefined' ? undefined : global;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_SELF_53bb20457401453d: function() {
            const ret = typeof self === 'undefined' ? undefined : self;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_WINDOW_b5e0810bfecb7feb: function() {
            const ret = typeof window === 'undefined' ? undefined : window;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_status_cb85b6c8d1769fa1: function(arg0) {
            const ret = arg0.status;
            return ret;
        },
        __wbg_stopPropagation_e4181c041abda4c3: function(arg0) {
            arg0.stopPropagation();
        },
        __wbg_stroke_19fa3f3ec093bc25: function(arg0) {
            arg0.stroke();
        },
        __wbg_style_f499e599ac70277f: function(arg0) {
            const ret = arg0.style;
            return ret;
        },
        __wbg_tagName_775bb05619a5c52f: function(arg0, arg1) {
            const ret = arg1.tagName;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_target_e5cd9c7aa87dd8df: function(arg0) {
            const ret = arg0.target;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_text_5240eb2c41de8292: function() { return handleError(function (arg0) {
            const ret = arg0.text();
            return ret;
        }, arguments); },
        __wbg_then_656f253a5dd7d8ea: function(arg0, arg1, arg2) {
            const ret = arg0.then(arg1, arg2);
            return ret;
        },
        __wbg_then_e3f7f2d365708be8: function(arg0, arg1) {
            const ret = arg0.then(arg1);
            return ret;
        },
        __wbg_title_197eec64ce56dd78: function(arg0, arg1) {
            const ret = arg1.title;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_toISOString_51ebc75332aba76a: function(arg0) {
            const ret = arg0.toISOString();
            return ret;
        },
        __wbg_top_2d45cda4e060d8bf: function(arg0) {
            const ret = arg0.top;
            return ret;
        },
        __wbg_type_17ee7b925b1d2343: function(arg0, arg1) {
            const ret = arg1.type;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_value_df0a0e29a4d182fe: function(arg0, arg1) {
            const ret = arg1.value;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_view_3b708d3bdaf3fc96: function(arg0) {
            const ret = arg0.view;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_width_babc5dc7654771b1: function(arg0) {
            const ret = arg0.width;
            return ret;
        },
        __wbg_width_d3c8d417d821d2fd: function(arg0) {
            const ret = arg0.width;
            return ret;
        },
        __wbg_writeText_6b6a85b68a7dd3eb: function(arg0, arg1, arg2) {
            const ret = arg0.writeText(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbindgen_generic_0000000000000001: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Boolean], shim_idx: 20, ret: String, inner_ret: Some(String) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___bool__alloc_6305ea3061e26555___string__String__true_);
            return ret;
        },
        __wbindgen_generic_0000000000000002: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Boolean], shim_idx: 22, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___bool______true_);
            return ret;
        },
        __wbindgen_generic_0000000000000003: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Externref], shim_idx: 3429, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue______true_);
            return ret;
        },
        __wbindgen_generic_0000000000000004: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Externref], shim_idx: 3471, ret: Result(Unit), inner_ret: Some(Result(Unit)) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue__core_6cbbb7b27edaa18e___result__Result_____wasm_bindgen_535308e7cad58147___JsError___true_);
            return ret;
        },
        __wbindgen_generic_0000000000000005: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [F64], shim_idx: 24, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___f64______true_);
            return ret;
        },
        __wbindgen_generic_0000000000000006: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [F64], shim_idx: 28, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___f64______true__1_);
            return ret;
        },
        __wbindgen_generic_0000000000000007: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("CloseEvent")], shim_idx: 1, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true_);
            return ret;
        },
        __wbindgen_generic_0000000000000008: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("ErrorEvent")], shim_idx: 1, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__155);
            return ret;
        },
        __wbindgen_generic_0000000000000009: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("Event")], shim_idx: 3402, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__1_);
            return ret;
        },
        __wbindgen_generic_000000000000000a: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("Event")], shim_idx: 3429, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue______true__157);
            return ret;
        },
        __wbindgen_generic_000000000000000b: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("KeyboardEvent")], shim_idx: 1, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__158);
            return ret;
        },
        __wbindgen_generic_000000000000000c: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("MessageEvent")], shim_idx: 1, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__159);
            return ret;
        },
        __wbindgen_generic_000000000000000d: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [NamedExternref("MouseEvent")], shim_idx: 1, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__160);
            return ret;
        },
        __wbindgen_generic_000000000000000e: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Ref(NamedExternref("FocusEvent"))], shim_idx: 12, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures________invoke___web_sys_b34d5e539f98250___features__gen_FocusEvent__FocusEvent______true_);
            return ret;
        },
        __wbindgen_generic_000000000000000f: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Ref(NamedExternref("KeyboardEvent"))], shim_idx: 12, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures________invoke___web_sys_b34d5e539f98250___features__gen_FocusEvent__FocusEvent______true__162);
            return ret;
        },
        __wbindgen_generic_0000000000000010: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [String], shim_idx: 15, ret: String, inner_ret: Some(String) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___alloc_6305ea3061e26555___string__String__alloc_6305ea3061e26555___string__String__true_);
            return ret;
        },
        __wbindgen_generic_0000000000000011: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [], shim_idx: 26, ret: String, inner_ret: Some(String) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke___alloc_6305ea3061e26555___string__String__true_);
            return ret;
        },
        __wbindgen_generic_0000000000000012: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [], shim_idx: 3404, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true_);
            return ret;
        },
        __wbindgen_generic_0000000000000013: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [], shim_idx: 3424, ret: Unit, inner_ret: Some(Unit) }, mutable: false }) -> Externref`.
            const ret = makeClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true__1_);
            return ret;
        },
        __wbindgen_generic_0000000000000014: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [], shim_idx: 3432, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true__2_);
            return ret;
        },
        __wbindgen_generic_0000000000000015: function(arg0) {
            // Cast intrinsic for `F64 -> Externref`.
            const ret = arg0;
            return ret;
        },
        __wbindgen_generic_0000000000000016: function(arg0, arg1) {
            // Cast intrinsic for `Ref(String) -> Externref`.
            const ret = getStringFromWasm0(arg0, arg1);
            return ret;
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            table.set(0, undefined);
            table.set(1024, undefined);
            table.set(1025, null);
            table.set(1026, true);
            table.set(1027, false);
        },
    };
    return {
        __proto__: null,
        "./wo-ribbon-leptos_bg.js": import0,
    };
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true_(arg0, arg1) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true_(arg0, arg1);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true__1_(arg0, arg1) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true__1_(arg0, arg1);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true__2_(arg0, arg1) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke_______true__2_(arg0, arg1);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___alloc_6305ea3061e26555___string__String__true_(arg0, arg1) {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___alloc_6305ea3061e26555___string__String__true_(arg0, arg1);
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue______true_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue______true_(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true_(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__155(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__155(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__1_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__1_(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue______true__157(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue______true__157(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__158(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__158(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__159(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__159(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__160(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___web_sys_b34d5e539f98250___features__gen_CloseEvent__CloseEvent______true__160(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures________invoke___web_sys_b34d5e539f98250___features__gen_FocusEvent__FocusEvent______true_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures________invoke___web_sys_b34d5e539f98250___features__gen_FocusEvent__FocusEvent______true_(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures________invoke___web_sys_b34d5e539f98250___features__gen_FocusEvent__FocusEvent______true__162(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures________invoke___web_sys_b34d5e539f98250___features__gen_FocusEvent__FocusEvent______true__162(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue__core_6cbbb7b27edaa18e___result__Result_____wasm_bindgen_535308e7cad58147___JsError___true_(arg0, arg1, arg2) {
    const ret = wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___wasm_bindgen_535308e7cad58147___JsValue__core_6cbbb7b27edaa18e___result__Result_____wasm_bindgen_535308e7cad58147___JsError___true_(arg0, arg1, arg2);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___js_sys_43f7aebac7fbdb72___Function_fn_wasm_bindgen_535308e7cad58147___JsValue_____wasm_bindgen_535308e7cad58147___sys__Undefined___js_sys_43f7aebac7fbdb72___Function_fn_wasm_bindgen_535308e7cad58147___JsValue_____wasm_bindgen_535308e7cad58147___sys__Undefined_______true_(arg0, arg1, arg2, arg3) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___js_sys_43f7aebac7fbdb72___Function_fn_wasm_bindgen_535308e7cad58147___JsValue_____wasm_bindgen_535308e7cad58147___sys__Undefined___js_sys_43f7aebac7fbdb72___Function_fn_wasm_bindgen_535308e7cad58147___JsValue_____wasm_bindgen_535308e7cad58147___sys__Undefined_______true_(arg0, arg1, arg2, arg3);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___bool______true_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___bool______true_(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___bool__alloc_6305ea3061e26555___string__String__true_(arg0, arg1, arg2) {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___bool__alloc_6305ea3061e26555___string__String__true_(arg0, arg1, arg2);
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___alloc_6305ea3061e26555___string__String__alloc_6305ea3061e26555___string__String__true_(arg0, arg1, arg2) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ptr0 = passStringToWasm0(arg2, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___alloc_6305ea3061e26555___string__String__alloc_6305ea3061e26555___string__String__true_(arg0, arg1, ptr0, len0);
        deferred2_0 = ret[0];
        deferred2_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___f64______true_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___f64______true_(arg0, arg1, arg2);
}

function wasm_bindgen_535308e7cad58147___convert__closures_____invoke___f64______true__1_(arg0, arg1, arg2) {
    wasm.wasm_bindgen_535308e7cad58147___convert__closures_____invoke___f64______true__1_(arg0, arg1, arg2);
}


const __wbindgen_enum_BinaryType = ["blob", "arraybuffer"];


const __wbindgen_enum_ReadableStreamType = ["bytes"];
const IntoUnderlyingByteSourceFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_intounderlyingbytesource_free(ptr, 1));
const IntoUnderlyingSinkFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_intounderlyingsink_free(ptr, 1));
const IntoUnderlyingSourceFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_intounderlyingsource_free(ptr, 1));

function addToExternrefTable0(obj) {
    const idx = wasm.__externref_table_alloc();
    wasm.__wbindgen_externrefs.set(idx, obj);
    return idx;
}

const CLOSURE_DTORS = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(state => wasm.__wbindgen_destroy_closure(state.a, state.b));

function debugString(val) {
    switch (typeof val) {
        // primitive types
        case 'number':
        case 'boolean':
        case 'undefined':
        return `${val}`;
        case 'string':
        return JSON.stringify(val);
        case 'bigint':
        return `${val}n`;
        case 'symbol':
        return val.description !== undefined
            ? `Symbol(${val.description})`
            : 'Symbol';
        case 'function':
        return typeof val.name === 'string' && val.name !== ''
            ? `Function(${val.name})`
            : 'Function';
        case 'object': {
            if (val === null) {
                return 'null';
            }
            // objects
            if (Array.isArray(val)) {
                return '[' + Array.from(val, debugString).join(', ') + ']';
            }
            // errors
            if (val instanceof Error) {
                return `${val.name}: ${val.message}\n${val.stack}`;
            }

            const toStringOutput = toString.call(val);
            // Test for built-in
            const className = /\[object ([^\]]+)\]/.exec(toStringOutput)?.[1];

            // Failed to match the standard '[object ClassName]'
            if (className === undefined) {
                return toStringOutput;
            }
            if (className === 'Object') {
                // we're a user defined class or Object
                // JSON.stringify avoids problems with cycles, and is generally much
                // easier than looping through ownProperties of `val`.
                try {
                    return 'Object(' + JSON.stringify(val) + ')';
                } catch (_) {
                    return 'Object';
                }
            }
            // TODO we could test for more things here, like `Set`s and `Map`s.
            return className;
        }
        // Per MDN: 'This list of values is exhaustive.'
        // https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Operators/typeof#description
    }
}

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

function getClampedArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ClampedArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

let cachedDataViewMemory0 = null;
function getDataViewMemory0() {
    if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
        cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
    }
    return cachedDataViewMemory0;
}

function getStringFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return decodeText(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

let cachedUint8ClampedArrayMemory0 = null;
function getUint8ClampedArrayMemory0() {
    if (cachedUint8ClampedArrayMemory0 === null || cachedUint8ClampedArrayMemory0.byteLength === 0) {
        cachedUint8ClampedArrayMemory0 = new Uint8ClampedArray(wasm.memory.buffer);
    }
    return cachedUint8ClampedArrayMemory0;
}

function handleError(f, args) {
    try {
        return f.apply(this, args);
    } catch (e) {
        const idx = addToExternrefTable0(e);
        wasm.__wbindgen_exn_store(idx);
    }
}

function isLikeNone(x) {
    return x === undefined || x === null;
}

function makeClosure(arg0, arg1, f) {
    const state = { a: arg0, b: arg1, cnt: 1 };
    const real = (...args) => {

        // First up with a closure we increment the internal reference
        // count. This ensures that the Rust closure environment won't
        // be deallocated while we're invoking it.
        state.cnt++;
        try {
            return f(state.a, state.b, ...args);
        } finally {
            real._wbg_cb_unref();
        }
    };
    real._wbg_cb_unref = () => {
        if (--state.cnt === 0) {
            wasm.__wbindgen_destroy_closure(state.a, state.b);
            state.a = 0;
            CLOSURE_DTORS.unregister(state);
        }
    };
    CLOSURE_DTORS.register(real, state, state);
    return real;
}

function makeMutClosure(arg0, arg1, f) {
    const state = { a: arg0, b: arg1, cnt: 1 };
    const real = (...args) => {

        // First up with a closure we increment the internal reference
        // count. This ensures that the Rust closure environment won't
        // be deallocated while we're invoking it.
        state.cnt++;
        const a = state.a;
        state.a = 0;
        try {
            return f(a, state.b, ...args);
        } finally {
            state.a = a;
            real._wbg_cb_unref();
        }
    };
    real._wbg_cb_unref = () => {
        if (--state.cnt === 0) {
            wasm.__wbindgen_destroy_closure(state.a, state.b);
            state.a = 0;
            CLOSURE_DTORS.unregister(state);
        }
    };
    CLOSURE_DTORS.register(real, state, state);
    return real;
}

function passArray8ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 1, 1) >>> 0;
    getUint8ArrayMemory0().set(arg, ptr / 1);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeFromExternrefTable0(idx) {
    const value = wasm.__wbindgen_externrefs.get(idx);
    wasm.__externref_table_dealloc(idx);
    return value;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(bytes) {
    numBytesDecoded += bytes.length;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
        cachedTextDecoder.decode();
        numBytesDecoded = bytes.length;
    }
    return cachedTextDecoder.decode(bytes);
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedDataViewMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    cachedUint8ClampedArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (!module.ok) {
            throw new Error(`failed to fetch Wasm: ${module.status} ${module.statusText} fetching '${module.url}'`);
        }

        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

let __wbg_init_promise;
async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;
    if (__wbg_init_promise === undefined) {
        __wbg_init_promise = __wbg_init_once(module_or_path);
        __wbg_init_promise.catch(() => { __wbg_init_promise = undefined; });
    }
    return __wbg_init_promise;
}

async function __wbg_init_once(module_or_path) {

    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('wo-ribbon-leptos_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
