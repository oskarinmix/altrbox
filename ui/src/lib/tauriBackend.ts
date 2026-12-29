import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Backend, EngineEvent } from "./api";

export const tauriBackend: Backend = {
  addAccount: (email, password) => invoke("add_account", { email, password }),
  reconnectAccount: (accountId, password) => invoke("reconnect_account", { accountId, password }),
  listAccounts: () => invoke("list_accounts"),
  removeAccount: (accountId) => invoke("remove_account", { accountId }),
  passwordsPersist: () => invoke("passwords_persist"),
  syncNow: () => invoke("sync_now"),
  listSenders: (query) => invoke("list_senders", { query }),
  listMessages: (query) => invoke("list_messages", { query }),
  openMessage: (messageId) => invoke("open_message", { messageId }),
  loadRemoteImages: (messageId) => invoke("load_remote_images", { messageId }),
  previewTrash: (selection) => invoke("preview_trash", { selection }),
  confirmTrash: (previewId, acceptTransactional) =>
    invoke("confirm_trash", { previewId, acceptTransactional }),
  listLabels: (accountIds) => invoke("list_labels", { accountIds }),
  addLabel: (selection, label) => invoke("add_label", { selection, label }),
  setSeen: (selection, seen) => invoke("set_seen", { selection, seen }),
  setInInbox: (selection, inInbox) => invoke("set_in_inbox", { selection, inInbox }),
  countMessages: (scopes) => invoke("count_messages", { scopes }),
  listRules: () => invoke("list_rules"),
  saveRule: (ruleId, draft) => invoke("save_rule", { ruleId, draft }),
  deleteRule: (ruleId) => invoke("delete_rule", { ruleId }),
  previewRule: (draft) => invoke("preview_rule", { draft }),
  applyRule: (ruleId) => invoke("apply_rule", { ruleId }),
  undoOperation: (operationId) => invoke("undo_operation", { operationId }),
  resumeOperation: (operationId) => invoke("resume_operation", { operationId }),
  listOperations: () => invoke("list_operations"),
  previewUnsubscribe: (accountIds, groupBy, keys) =>
    invoke("preview_unsubscribe", { accountIds, groupBy, keys }),
  confirmUnsubscribe: (previewId) => invoke("confirm_unsubscribe", { previewId }),
  setSenderProtected: (addresses, isProtected) =>
    invoke("set_sender_protected", { addresses, isProtected }),
  setSenderPinned: (key, isPinned) => invoke("set_sender_pinned", { key, isPinned }),
  openExternal: (url) => invoke("open_external", { url }),
  onEvent: (listener) => listen<EngineEvent>("engine", (event) => listener(event.payload)),
};
