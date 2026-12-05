/** Extract only the invitation URL from rendered plain text, excluding sentence punctuation. */
export function capturedInvitationEmail(text: string | undefined) {
  const match = text?.match(/(https?:\/\/[^\s"'<>]+\/invite\/(staff|teacher|guardian|school-creation|school-ownership)\/[\w-]+(?:#token=[\w%-]+)?)/)
  if (!match)
    return undefined
  const url = new URL(match[1]!)
  const token = ['school-creation', 'school-ownership'].includes(match[2]!) ? new URLSearchParams(url.hash.slice(1)).get('token') : url.pathname.split('/').at(-1)
  if (!token)
    return undefined
  return { inviteUrl: url.toString(), role: match[2]!, token }
}
