//! One module per database engine. To add Oracle or Cassandra:
//! 1. add a variant to `config::Target`
//! 2. create `engines/<engine>.rs` implementing `HealthCheck`
//! 3. add a match arm below.

mod mongo;
mod mssql;

use crate::check::HealthCheck;
use crate::config::{Defaults, Target};

pub fn build(target: Target, _defaults: &Defaults) -> Box<dyn HealthCheck> {
    match target {
        Target::Mssql(t) => Box::new(mssql::Mssql::new(t)),
        Target::Mongodb(t) => Box::new(mongo::Mongo::new(t)),
    }
}
