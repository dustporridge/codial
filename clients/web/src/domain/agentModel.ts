import type { ConfigOption } from '@/api/acp';

export function modelError(message: string): string {
  if (!/model_not_in_accessible_catalog|model_not_found|not supported when using Codex with a ChatGPT account/i.test(message)) {
    return message;
  }
  const model = message.match(/model ['"`]?([\w.-]+)['"`]? is not supported/i)?.[1]
    ?? message.match(/The '([\w.-]+)' model/i)?.[1];
  return `当前连接无法使用模型${model ? ' ' + model : ''}。请检查 Agent 设置中的适配器版本及登录工作区，或在输入框上方切换模型后重试。`;
}

export function rememberModel(agent: string, model: string) {
  try {
    localStorage.setItem('codial.acp.model.' + agent, model);
  } catch { /* Browser storage is optional. */ }
}

export function preferredModel(agent: string, options?: ConfigOption[]) {
  const option = options?.find(o => o.id === 'model');
  if (!option) return;
  try {
    const saved = localStorage.getItem('codial.acp.model.' + agent);
    if (saved && saved !== option.currentValue &&
        option.options?.flatMap(o => o.options ?? [o]).some(o => o.value === saved)) {
      return saved;
    }
  } catch { /* Use the agent default when browser storage is disabled. */ }
}
