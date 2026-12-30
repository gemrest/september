#![deny(
  warnings,
  nonstandard_style,
  unused,
  future_incompatible,
  rust_2018_idioms,
  unsafe_code
)]
#![deny(clippy::all, clippy::nursery, clippy::pedantic)]

mod environment;
mod gemini;
mod html;
mod http09;
mod proxy;
mod response;
mod robots;
mod route;

use actix_web::web;

#[actix_web::main]
async fn main() -> std::io::Result<()> {
  if dotenvy::dotenv().is_err_and(|error| !error.not_found()) {
    eprintln!(
      "Could not fully load .env. Check the file and quote values containing \
       spaces or #."
    );
  }

  pretty_env_logger::formatted_builder()
    .parse_filters(
      &std::env::var("RUST_LOG")
        .unwrap_or_else(|_| "september=warn,actix_web=info".to_string()),
    )
    .init();

  let server = actix_web::HttpServer::new(move || {
    actix_web::App::new()
      .default_service(web::to(response::respond))
      .wrap(actix_web::middleware::Logger::default())
  })
  .bind(("0.0.0.0", environment::ENVIRONMENT.port))?;

  for address in server.addrs() {
    log::info!("HTTP server listening on {address}");
  }

  if environment::ENVIRONMENT.http09 {
    tokio::spawn(http09::serve());
  }

  server.run().await
}
