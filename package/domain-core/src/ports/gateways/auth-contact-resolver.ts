export interface AuthContact {
  email?: string
  phone?: string
}

export interface AuthContactResolverPort {
  canSignInWithContact?: (channel: 'email' | 'phone', value: string) => Promise<boolean>
  resolveBySubjectId: (subjectId: string) => Promise<AuthContact | undefined>
  hasAccountForEmail?: (email: string) => Promise<boolean>
  hasAccountForPhone?: (phone: string) => Promise<boolean>
}
