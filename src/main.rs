// SPDX-License-Identifier: GPL-2.0-only
#![allow(non_snake_case)]

mod controller;
mod model;
mod repository;
mod service;
mod view;

use std::env;
use std::process;

fn main() {
    let argumentos: Vec<String> = env::args().skip(1).collect();
    match controller::controladorCli::despachar(&argumentos) {
        Ok(codigo) => process::exit(codigo),
        Err(error) => {
            eprintln!("ERROR: {error}");
            process::exit(1);
        }
    }
}
