import appRouter from '@/app-router'
import createApp from '@/http/create-app'
import configureOpenAPI from '@/http/openapi'

const app = createApp()

configureOpenAPI(app)

const routes = [appRouter] as const

routes.forEach((route) => {
  app.route('/', route)
})

export type AppType = typeof routes[number]

export default app
