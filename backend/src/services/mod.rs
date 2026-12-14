//! Orchestration: database + domain rules + notifications inside one transaction.
pub mod agent;
pub mod audit;
pub mod bookings;
pub mod inbox;
pub mod notify;
pub mod vacancy;
